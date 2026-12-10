use crate::search_support::{asks, footer_of, shown};
use postio_config::paths::Platform;
use postio_config::{Config, FocusConfig};
use postio_core::{Command, CommandId, MessageTarget};
use postio_focus::{
    DigestPage, DigestView, Effect, FocusController, Host, Input, Intent, Policy, Reply, Request,
    RowFacts, Rows, RuleView, SurfaceKind,
};
use postio_model::listing::{Cadence, MessageSummary, ThreadSummary};
use postio_model::summary::{DigestSummary, SummaryReference, SummaryStatement};
use postio_model::{DeliveryId, EmailAddress, MessageId, ThreadId};
use postio_ui::focus_list::{Digest, FocusRow};
use postio_ui::keymap::KeyContext;

const DELIVERY: i64 = 40;

fn message(id: i64, name: &str, address: &str, subject: &str) -> MessageSummary {
    MessageSummary {
        validation_code: None,
        id: MessageId::new(id),
        thread: Some(ThreadId::new(id + 1000)),
        from: Some(EmailAddress::new(Some(name), address)),
        subject: Some(subject.to_owned()),
        preview: None,
        received_at: jiff::Timestamp::now(),
        seen: false,
        flagged: false,
        answered: false,
        send_state: None,
        send_at: None,
        has_attachments: false,
        thread_count: 1,
        to: Vec::new(),
    }
}

struct List;

impl List {
    fn digest() -> Digest {
        Digest {
            delivery: DeliveryId::new(DELIVERY),
            rule: "Newsletters".to_owned(),
            cadence: Some(Cadence::Weekly),
            count: 3,
            senders: vec![EmailAddress::new(Some("Ledger"), "news@ledger.example")],
            summary_line: None,
            at: jiff::Timestamp::now(),
        }
    }
}

impl Rows for List {
    fn len(&self) -> u32 {
        3
    }
    fn facts(&self, position: u32) -> Option<RowFacts> {
        self.row(position).map(|row| RowFacts::of(&row))
    }
    fn position_of(&self, id: MessageId) -> Option<u32> {
        (0..3).find(|at| self.facts(*at).is_some_and(|row| row.id == id))
    }
    fn row(&self, position: u32) -> Option<FocusRow> {
        match position {
            0 => Some(FocusRow::Digest(List::digest())),
            1 | 2 => {
                let id = 100 + i64::from(position);
                let summary = message(id, "Ada", "ada@example.com", "Plans");
                Some(FocusRow::conversation(ThreadSummary {
                    id: summary.thread,
                    subject: summary.subject.clone(),
                    representative: summary,
                    participants: Vec::new(),
                    message_count: 1,
                    unread_count: 1,
                    flagged: false,
                    has_attachments: false,
                    last_at: jiff::Timestamp::now(),
                    marker: None,
                    copies: Vec::new(),
                    muted: None,
                    blocked: false,
                }))
            }
            _ => None,
        }
    }
}

fn mac() -> FocusController {
    FocusController::new(Policy::for_platform(Platform::Apple))
}

fn linux() -> FocusController {
    FocusController::new(Policy::for_platform(Platform::Freedesktop))
}

fn config(model: bool) -> FocusConfig {
    let mut text =
        "[[focus.digests]]\nname = \"Newsletters\"\nmatch = [\"from:news@ledger.example\"]\n\
                    cadence = \"weekly\"\nday = \"sunday\"\nat = \"09:00\"\n"
            .to_owned();
    if model {
        text.push_str(
            "[focus.model]\nendpoint = \"http://127.0.0.1:11434/v1\"\nmodel = \"a-small-model\"\n",
        );
    }
    Config::from_toml_str(&text).expect("a config").focus
}

fn run(focus: &mut FocusController, command: CommandId) -> Vec<Effect> {
    focus.handle_on(Input::Command(command), &List)
}

fn drawn(effects: &[Effect]) -> Option<DigestView> {
    shown(effects)
        .into_iter()
        .rev()
        .find_map(|intent| match intent {
            Intent::Digest(view) => Some(*view),
            _ => None,
        })
}

fn held() -> Vec<MessageSummary> {
    vec![
        message(1, "Ledger", "news@ledger.example", "Rates"),
        message(2, "Forge", "builds@forge.example", "Build 12"),
        message(3, "Ledger", "news@ledger.example", "Trains"),
    ]
}

fn summary() -> DigestSummary {
    let statement = |topic: &str, number: u32, message: i64, excerpt: &str| SummaryStatement {
        topic: topic.to_owned(),
        text: format!("Something about {topic}."),
        reference: SummaryReference {
            number,
            message: MessageId::new(message),
            excerpt: excerpt.to_owned(),
        },
    };
    DigestSummary {
        statements: vec![
            statement("Rates", 1, 1, "rates held"),
            statement("Trains", 2, 3, "the line opens"),
        ],
        messages: 3,
        senders: 2,
    }
}

fn open(focus: &mut FocusController, config: FocusConfig) -> (Vec<Effect>, Vec<Effect>) {
    let _ = focus.handle(Input::Config(config));
    let _ = focus.landed(&List, true);
    let opening = run(focus, CommandId::OpenMessage);
    let mut landed = Vec::new();
    for (ticket, request) in asks(&opening) {
        let Request::DigestRead { stamp, summary, .. } = request else {
            continue;
        };
        landed.extend(focus.handle_on(
            Input::Reply(
                ticket,
                Reply::DigestRead {
                    stamp,
                    rows: Ok(held()),
                    summary: summary.then(summary_of),
                },
            ),
            &List,
        ));
    }
    (opening, landed)
}

fn summary_of() -> DigestSummary {
    summary()
}

#[test]
fn a_digest_opens_on_its_summary_with_a_model_and_on_its_list_without() {
    let mut focus = mac();
    let (opening, landed) = open(&mut focus, config(true));
    assert!(shown(&opening).contains(&Intent::OpenDigest {
        row: MessageId::new(-DELIVERY)
    }));
    assert!(
        asks(&opening).iter().any(|(_, request)| matches!(
            request,
            Request::DigestRead { delivery, summary: true, .. } if delivery.get() == DELIVERY
        )),
        "with a model the summary is read: {opening:?}"
    );
    assert_eq!(focus.key_context(), KeyContext::Digest);
    let view = drawn(&landed).expect("drawn once read");
    assert_eq!(view.page, DigestPage::Summary);
    assert_eq!(view.focused_reference, Some(0));
    assert_eq!(view.title, "Weekly \u{b7} Newsletters");
    let numbers: Vec<u32> = view
        .topics
        .iter()
        .flat_map(|topic| topic.statements.iter().map(|statement| statement.number))
        .collect();
    assert_eq!(numbers, [1, 2], "numbered references");

    let mut focus = mac();
    let (opening, landed) = open(&mut focus, config(false));
    assert!(
        asks(&opening)
            .iter()
            .any(|(_, request)| matches!(request, Request::DigestRead { summary: false, .. }))
    );
    let view = drawn(&landed).expect("drawn once read");
    assert_eq!(view.page, DigestPage::List);
    assert_eq!(view.rows.len(), 3);
    assert_eq!(view.focused, Some(0));
}

#[test]
fn brackets_step_the_references_and_stop_at_the_ends() {
    let mut focus = mac();
    let _ = open(&mut focus, config(true));
    let view = drawn(&run(&mut focus, CommandId::NextReference)).expect("redrawn");
    assert_eq!(view.focused_reference, Some(1));
    assert_eq!(view.focused, Some(2));
    let view = drawn(&run(&mut focus, CommandId::NextReference)).expect("redrawn");
    assert_eq!(view.focused_reference, Some(1), "clamped at the last");
    let view = drawn(&run(&mut focus, CommandId::PrevReference)).expect("redrawn");
    assert_eq!(view.focused_reference, Some(0));
}

#[test]
fn return_opens_the_references_email_in_the_digest_and_esc_returns_to_it() {
    for mut focus in [mac(), linux()] {
        let _ = open(&mut focus, config(true));
        let _ = run(&mut focus, CommandId::NextReference);
        let effects = run(&mut focus, CommandId::OpenMessage);
        assert!(
            shown(&effects).contains(&Intent::OpenMessage {
                message: MessageId::new(3),
                index: 2,
                total: 3,
                host: Host::Digest,
            }),
            "{effects:?}"
        );
        assert!(
            !shown(&effects).contains(&Intent::CloseSurface(SurfaceKind::Digest)),
            "the digest's own window"
        );
        let view = drawn(&effects).expect("the email page");
        assert_eq!(view.page, DigestPage::Email);
        let email = view.email.expect("the email");
        assert_eq!(email.message, MessageId::new(3));
        assert_eq!(email.excerpt.as_deref(), Some("the line opens"));
        assert_eq!(
            email.banner.as_deref(),
            Some(postio_ui::digest::cited_banner(2).as_str())
        );
        let back = drawn(&run(&mut focus, CommandId::Back)).expect("back to the summary");
        assert_eq!(back.page, DigestPage::Summary);
        assert_eq!(back.focused_reference, Some(1), "the same reference");
        assert_eq!(focus.key_context(), KeyContext::Digest);
    }
}

#[test]
fn undoing_the_window_s_archive_puts_the_cursor_back_on_the_digests_row() {
    let mut focus = mac();
    let _ = open(&mut focus, config(true));
    let _ = run(&mut focus, CommandId::Archive);
    let _ = run(&mut focus, CommandId::NextMessage);
    let _ = focus.handle(Input::Event(postio_core::Event::UndoPerformed {
        description: "Archived a digest".into(),
    }));
    let back = shown(&focus.landed(&List, false));
    assert!(
        back.iter()
            .any(|intent| matches!(intent, Intent::Cursor { position: 0, .. })),
        "{back:?}"
    );
}

#[test]
fn archive_archives_the_whole_delivery() {
    let mut focus = mac();
    let _ = open(&mut focus, config(true));
    let effects = run(&mut focus, CommandId::Archive);
    assert!(
        asks(&effects).iter().any(|(_, request)| *request
            == Request::Post(Command::ArchiveDigest {
                delivery: DeliveryId::new(DELIVERY),
                archived: true,
            })),
        "{effects:?}"
    );
    assert!(shown(&effects).contains(&Intent::CloseSurface(SurfaceKind::Digest)));
}

#[test]
fn shift_d_stops_digesting_the_sender_only_once_confirmed() {
    let mut focus = mac();
    let _ = open(&mut focus, config(false));
    let _ = run(&mut focus, CommandId::NextMessage);
    let effects = run(&mut focus, CommandId::StopDigestingSender);
    assert!(asks(&effects).is_empty(), "nothing before the answer");
    let confirm = shown(&effects)
        .into_iter()
        .find_map(|intent| match intent {
            Intent::Confirm(confirm) => Some(confirm),
            _ => None,
        })
        .expect("D asks first");
    assert_eq!(
        confirm.heading,
        postio_ui::focus_target::stop_digesting_title("builds@forge.example")
    );
    assert_eq!(confirm.body, postio_ui::focus_target::STOP_DIGESTING_BODY);
    let effects = focus.handle_on(Input::Confirmed(confirm.token), &List);
    assert_eq!(
        asks(&effects)
            .into_iter()
            .map(|(_, asked)| asked)
            .collect::<Vec<_>>(),
        vec![Request::Post(Command::StopDigestingSender {
            target: MessageTarget::Messages(vec![MessageId::new(2)]),
            stopped: true,
            kept: None,
        })]
    );
    assert!(
        focus
            .handle_on(Input::Confirmed(confirm.token), &List)
            .is_empty()
    );
}

#[test]
fn u_unsubscribes_from_the_focused_messages_list() {
    let mut focus = mac();
    let _ = open(&mut focus, config(false));
    let effects = run(&mut focus, CommandId::Unsubscribe);
    let [(ticket, Request::Unsubscribe(message))] = asks(&effects)[..] else {
        panic!("U asks: {effects:?}");
    };
    assert_eq!(message, MessageId::new(1));
    let effects = focus.handle_on(
        Input::Reply(ticket, Reply::Unsubscribed(Ok("Ledger".to_owned()))),
        &List,
    );
    assert!(shown(&effects).iter().any(|intent| matches!(
        intent,
        Intent::Toast { text, .. } if *text == postio_ui::focus_target::unsubscribed("Ledger")
    )));
}

#[test]
fn on_the_mac_a_message_from_the_digests_list_opens_in_the_digests_window() {
    let mut focus = mac();
    let _ = open(&mut focus, config(false));
    let _ = run(&mut focus, CommandId::NextMessage);
    let effects = run(&mut focus, CommandId::OpenMessage);
    assert!(
        shown(&effects).contains(&Intent::OpenMessage {
            message: MessageId::new(2),
            index: 1,
            total: 3,
            host: Host::Digest,
        }),
        "{effects:?}"
    );
    assert!(!shown(&effects).contains(&Intent::CloseSurface(SurfaceKind::Digest)));
    assert_eq!(drawn(&effects).expect("in place").page, DigestPage::Email);
    assert_eq!(focus.key_context(), KeyContext::Digest);
    let effects = run(&mut focus, CommandId::NextMessage);
    assert!(shown(&effects).contains(&Intent::OpenMessage {
        message: MessageId::new(3),
        index: 2,
        total: 3,
        host: Host::Digest,
    }));
    let back = drawn(&run(&mut focus, CommandId::Back)).expect("back to the list");
    assert_eq!(back.page, DigestPage::List);

    let mut focus = linux();
    let _ = open(&mut focus, config(false));
    let effects = run(&mut focus, CommandId::OpenMessage);
    assert!(shown(&effects).contains(&Intent::OpenMessage {
        message: MessageId::new(1),
        index: 0,
        total: 3,
        host: Host::Own,
    }));
    assert_eq!(focus.key_context(), KeyContext::Reader);
    let _ = run(&mut focus, CommandId::Back);
    assert_eq!(focus.key_context(), KeyContext::Digest);
}

#[test]
fn a_digest_takes_no_verb_meant_for_the_list_behind_it() {
    let mut focus = mac();
    let _ = open(&mut focus, config(false));
    assert_eq!(focus.key_context(), KeyContext::Digest);
    let _ = focus.handle_on(Input::Point(1), &List);
    for command in [CommandId::Delete, CommandId::ToggleRead] {
        let effects = run(&mut focus, command);
        assert!(asks(&effects).is_empty(), "{command:?}: {effects:?}");
    }
}

fn rule(effects: &[Effect]) -> Option<RuleView> {
    shown(effects)
        .into_iter()
        .rev()
        .find_map(|intent| match intent {
            Intent::OpenRule(view) | Intent::Rule(view) => Some(*view),
            _ => None,
        })
}

#[test]
fn d_opens_the_rule_dialog_filled_in_with_the_senders_and_a_preview() {
    let mut focus = mac();
    let _ = focus.landed(&List, true);
    let _ = run(&mut focus, CommandId::NextMessage);
    let effects = run(&mut focus, CommandId::DigestRule);
    let view = rule(&effects).expect("the dialog opens");
    assert_eq!(view.heading, postio_ui::digest::new_rule_heading(1));
    assert_eq!(view.from.as_deref(), Some("ada@example.com"));
    assert_eq!(view.schedule, postio_ui::digest::Schedule::new_rule());
    assert_eq!(view.create, "Create");
    let [(ticket, Request::DigestPreview { queries, stamp, .. })] = &asks(&effects)[..] else {
        panic!("the preview is read: {effects:?}");
    };
    assert_eq!(queries, &["from:ada@example.com".to_owned()]);
    assert_eq!(focus.key_context(), KeyContext::List, "a dialog's keys");
    let preview = postio_client::protocol::DigestPreview {
        count: 9,
        first: vec![message(5, "Ada", "ada@example.com", "Plans")],
    };
    let effects = focus.handle_on(
        Input::Reply(
            *ticket,
            Reply::DigestPreview {
                stamp: *stamp,
                answer: Ok(preview),
            },
        ),
        &List,
    );
    let view = rule(&effects).expect("redrawn with the preview");
    assert_eq!(
        view.preview_heading.as_deref(),
        Some(postio_ui::digest::preview_heading(9).as_str())
    );
    assert_eq!(view.more.as_deref(), Some("and 8 more"));

    let effects = focus.handle_on(Input::RuleCreate, &List);
    let [
        (
            ticket,
            Request::SaveDigestRule {
                replacing,
                draft,
                stamp,
            },
        ),
    ] = &asks(&effects)[..]
    else {
        panic!("Create writes: {effects:?}");
    };
    assert_eq!(*replacing, None);
    assert_eq!(draft.name, "Ada");
    let effects = focus.handle_on(
        Input::Reply(
            *ticket,
            Reply::RuleSaved {
                stamp: *stamp,
                answer: Ok(()),
            },
        ),
        &List,
    );
    assert!(shown(&effects).contains(&Intent::CloseSurface(SurfaceKind::Dialog)));
    assert!(shown(&effects).iter().any(|intent| matches!(
        intent,
        Intent::Toast { text, .. } if *text == postio_ui::focus_target::rule_saved("Ada")
    )));
}

#[test]
fn d_in_a_digest_edits_its_rule() {
    let mut focus = mac();
    let _ = open(&mut focus, config(false));
    let view = rule(&run(&mut focus, CommandId::DigestRule)).expect("the dialog opens");
    assert_eq!(
        view.heading,
        postio_ui::digest::edit_rule_heading("Newsletters")
    );
    assert_eq!(view.create, "Save");
    assert_eq!(view.from.as_deref(), Some("from:news@ledger.example"));
}

/// The controller closes the rule sheet and the Mac says nothing back, so the list's keys are not
/// swallowed.
#[test]
fn back_on_the_rule_dialog_gives_the_keyboard_back() {
    let mut focus = mac();
    let _ = focus.landed(&List, true);
    let _ = run(&mut focus, CommandId::NextMessage);
    assert!(rule(&run(&mut focus, CommandId::DigestRule)).is_some());
    assert_eq!(
        shown(&run(&mut focus, CommandId::Back)),
        vec![
            Intent::CloseSurface(SurfaceKind::Dialog),
            Intent::KeyboardHome
        ]
    );
    assert!(!focus.has_surface(), "nothing is left over the list");
    assert!(
        !shown(&run(&mut focus, CommandId::NextMessage)).is_empty(),
        "`j` moves the cursor again"
    );
    assert!(
        rule(&run(&mut focus, CommandId::DigestRule)).is_some(),
        "and `d` opens a fresh dialog"
    );
}

/// The row before it must not stay up with reply, forward and archive for a message the cursor has
/// left (#2203).
#[test]
fn the_footer_on_a_digest_row_names_the_digest_not_the_row_before() {
    let mut focus = linux();
    let _ = run(&mut focus, CommandId::FirstMessage);
    let away = run(&mut focus, CommandId::NextMessage);
    assert_eq!(focus.cursor(), Some(1));
    let before = footer_of(&away).expect("a footer on a conversation");
    assert_ne!(before.title, "");
    let back = run(&mut focus, CommandId::PrevMessage);
    assert_eq!(focus.cursor(), Some(0));
    let footer = footer_of(&back).expect("the footer follows the cursor onto the digest");
    assert_eq!(footer.title, "Newsletters \u{b7} 3 messages");
    let said: Vec<&str> = footer.keys.iter().map(|(_, l)| l.as_str()).collect();
    assert_eq!(said, ["move", "open", "archive digest"]);
}

#[test]
fn a_rule_named_from_a_list_of_rules_opens_its_dialog_and_a_missing_one_says_so() {
    let mut focus = mac();
    let _ = focus.handle(Input::Config(config(false)));
    let effects = focus.handle_on(
        Input::EditRule {
            name: "Newsletters".to_owned(),
        },
        &List,
    );
    let view = rule(&effects).expect("the dialog opens");
    assert_eq!(
        view.heading,
        postio_ui::digest::edit_rule_heading("Newsletters")
    );
    assert_eq!(view.from.as_deref(), Some("from:news@ledger.example"));
    assert!(
        asks(&effects)
            .iter()
            .any(|(_, request)| matches!(request, Request::DigestPreview { .. })),
        "{effects:?}"
    );

    let mut other = mac();
    let effects = other.handle_on(
        Input::EditRule {
            name: "Gone".to_owned(),
        },
        &List,
    );
    assert!(rule(&effects).is_none());
    assert!(shown(&effects).iter().any(|intent| matches!(
        intent,
        Intent::Toast { text, .. } if text == postio_ui::focus_target::RULE_MISSING
    )));
}

fn rules_list(effects: &[Effect]) -> Option<Option<postio_focus::RulesListView>> {
    shown(effects)
        .into_iter()
        .rev()
        .find_map(|intent| match intent {
            Intent::RulesList(view) => Some(view.map(|view| *view)),
            _ => None,
        })
}

#[test]
fn g_r_lists_the_rules_with_what_they_hold_and_removes_one_once_confirmed() {
    let mut focus = mac();
    let _ = focus.handle(Input::Config(config(false)));
    let opened = run(&mut focus, CommandId::GoToDigestRules);
    let view = rules_list(&opened).flatten().expect("the list is drawn");
    assert_eq!(
        view.rows
            .iter()
            .map(|row| row.name.as_str())
            .collect::<Vec<_>>(),
        ["Newsletters"]
    );
    assert_eq!(view.cursor, Some(0));
    let (ticket, asked) = asks(&opened)
        .into_iter()
        .next()
        .expect("what each holds is read");
    let Request::DigestWaiting { names, stamp } = asked else {
        panic!("asked {asked:?}");
    };
    assert_eq!(names, ["Newsletters"]);
    let held = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::DigestWaiting {
                stamp,
                answer: Ok(vec![4]),
            },
        ),
        &List,
    );
    let view = rules_list(&held).flatten().expect("redrawn");
    assert_eq!(
        (view.rows[0].held, view.rows[0].holds.as_str()),
        (4, "holds 4")
    );

    let asked = run(&mut focus, CommandId::Delete);
    assert!(asks(&asked).is_empty(), "nothing before the answer");
    let confirm = shown(&asked)
        .into_iter()
        .find_map(|intent| match intent {
            Intent::Confirm(confirm) => Some(confirm),
            _ => None,
        })
        .expect("removing asks first");
    assert_eq!(
        confirm.heading,
        postio_ui::focus_target::remove_rule_title("Newsletters")
    );
    assert_eq!(confirm.body, postio_ui::digest::remove_body(4));
    let yes = focus.handle_on(Input::Confirmed(confirm.token), &List);
    let (ticket, asked) = asks(&yes).into_iter().next().expect("the rule is removed");
    let Request::DeleteDigestRule { name, stamp } = asked else {
        panic!("asked {asked:?}");
    };
    assert_eq!(name, "Newsletters");
    let gone = focus.handle_on(
        Input::Reply(
            ticket,
            Reply::DigestRuleDeleted {
                stamp,
                name,
                answer: Ok(4),
            },
        ),
        &List,
    );
    assert!(
        rules_list(&gone)
            .flatten()
            .expect("redrawn")
            .rows
            .is_empty()
    );
    assert!(shown(&gone).iter().any(|intent| matches!(
        intent,
        Intent::Toast { text, .. } if *text == postio_ui::focus_target::rule_removed("Newsletters", 4)
    )));
}

#[test]
fn return_on_a_rule_edits_it_and_linux_keeps_its_own_list() {
    let mut focus = mac();
    let _ = focus.handle(Input::Config(config(false)));
    let _ = run(&mut focus, CommandId::GoToDigestRules);
    let edit = run(&mut focus, CommandId::OpenMessage);
    assert_eq!(
        rules_list(&edit),
        Some(None),
        "the list makes way for the rule"
    );
    assert!(rule(&edit).is_some(), "and the rule opens in its sheet");

    let mut focus = linux();
    let _ = focus.handle(Input::Config(config(false)));
    assert_eq!(
        rules_list(&run(&mut focus, CommandId::GoToDigestRules)),
        None
    );
}

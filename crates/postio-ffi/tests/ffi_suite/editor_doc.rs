use postio_ffi::{EditorChangeFfi, EditorDoc, EditorRunKindFfi};
use serde::Deserialize;

const TABLE: &str = include_str!("../../../postio-ui/tests/data/composer-conformance.toml");

#[derive(Default)]
struct Storage(Vec<u16>);

impl Storage {
    fn take(&mut self, change: &EditorChangeFfi) {
        for patch in &change.patches {
            let range = patch.start_utf16 as usize..patch.end_utf16 as usize;
            self.0.splice(range, patch.insert.encode_utf16());
        }
    }

    fn string(&self) -> String {
        String::from_utf16(&self.0).expect("whole surrogate pairs")
    }
}

#[derive(Deserialize)]
struct Table {
    case: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    start: Option<String>,
    steps: Vec<Step>,
    expect: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Step {
    Text(String),
    Key(String),
    Command(String),
    Mark(String),
    Commit(String),
}

fn selector(key: &str) -> &'static str {
    match key {
        "Return" => "insertNewline:",
        "BackSpace" => "deleteBackward:",
        "Delete" => "deleteForward:",
        "Tab" => "insertTab:",
        "shift+Tab" => "insertBacktab:",
        other => panic!("{other}: no selector"),
    }
}

#[test]
fn every_script_in_the_conformance_table_leaves_its_draft_across_the_boundary() {
    let table: Table = toml::from_str(TABLE).expect("the table parses");
    let mut failures = Vec::new();
    for case in &table.case {
        let doc = EditorDoc::new();
        let mut storage = Storage::default();
        storage.take(&doc.load(case.start.clone().unwrap_or_else(|| "<p></p>".into())));
        let end = storage.0.len() as u32;
        storage.take(&doc.select(end, end));
        for step in &case.steps {
            let change = match step {
                Step::Text(text) => Some(doc.typed(text.clone())),
                Step::Key(key) => doc.perform(selector(key).to_owned()),
                Step::Command(id) => doc.command(id.clone()),
                Step::Mark(text) => {
                    doc.set_marked(Some(text.clone()));
                    None
                }
                Step::Commit(text) => Some(doc.commit_marked(text.clone())),
            };
            if let Some(change) = change {
                storage.take(&change);
            }
        }
        let made = postio_body::parse(&doc.html()).to_html();
        if made != case.expect {
            failures.push(format!(
                "{}: made {made}, wanted {}",
                case.name, case.expect
            ));
        }
        if storage.string() != doc.text() {
            failures.push(format!(
                "{}: the storage drifted from the projection",
                case.name
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn offsets_are_utf16_and_a_break_is_appkits_line_separator() {
    let doc = EditorDoc::new();
    let mut storage = Storage::default();
    storage.take(&doc.load("<p>🎉</p>".into()));
    storage.take(&doc.select(2, 2));
    storage.take(&doc.typed("a".into()));
    let change = doc.command("line_break".into()).expect("an edit");
    storage.take(&change);
    assert_eq!(storage.string(), "🎉a\u{2028}");
    assert_eq!((change.anchor_utf16, change.head_utf16), (4, 4));
    storage.take(&doc.perform("deleteBackward:".into()).expect("an edit"));
    storage.take(&doc.perform("deleteBackward:".into()).expect("an edit"));
    storage.take(&doc.perform("deleteBackward:".into()).expect("an edit"));
    assert_eq!(storage.string(), "");
}

#[test]
fn a_selector_that_is_not_an_edit_is_left_to_the_view() {
    let doc = EditorDoc::new();
    doc.load("<p>plain</p>".into());
    assert!(doc.perform("moveUp:".into()).is_none());
    assert!(
        doc.perform("insertTab:".into()).is_none(),
        "Tab outside a list moves the keyboard on"
    );
    assert!(doc.command("archive".into()).is_none());
    assert!(doc.set_link("javascript:alert(1)".into()).is_none());
}

#[test]
fn a_change_says_how_to_draw_what_it_touched() {
    let doc = EditorDoc::new();
    let opened = doc.load("<h2>Plan</h2><ul><li><p><b>one</b></p></li></ul>".into());
    assert_eq!(opened.restyle_start_utf16, 0);
    assert_eq!(
        opened.restyle_end_utf16,
        doc.text().encode_utf16().count() as u32
    );
    assert_eq!(opened.lines[0].heading, 2);
    assert!(opened.lines.iter().any(|line| line.list_depth == 1));
    assert!(
        opened
            .runs
            .iter()
            .any(|run| matches!(run.kind, EditorRunKindFfi::Prefix))
    );
    assert!(
        opened
            .runs
            .iter()
            .any(|run| matches!(run.kind, EditorRunKindFfi::Text { strong: true, .. }))
    );
    let typed = doc.typed("x".into());
    assert!(
        typed.restyle_end_utf16 - typed.restyle_start_utf16 < opened.restyle_end_utf16,
        "a keystroke restyles its own block, not the draft"
    );
}

#[test]
fn the_toolbar_hears_the_marks_at_the_caret() {
    let doc = EditorDoc::new();
    doc.load("<p><b>bold</b> plain</p>".into());
    assert_eq!(doc.select(2, 2).active, vec!["bold".to_owned()]);
    assert!(doc.select(7, 7).active.is_empty());
}

#[test]
fn a_reply_quote_folds_after_its_first_lines() {
    let doc = EditorDoc::new();
    let opened = doc.load(
        "<p>hi</p><blockquote data-postio-quoted=\"\"><p>1</p><p>2</p><p>3</p><p>4</p></blockquote>"
            .into(),
    );
    let folded = |change: &EditorChangeFfi| {
        change
            .runs
            .iter()
            .find_map(|run| match run.kind {
                EditorRunKindFfi::Quoted { folded_from_utf16 } => Some(folded_from_utf16),
                _ => None,
            })
            .expect("a reply quote")
    };
    assert!(folded(&opened).is_some(), "four lines fold after three");
    assert_eq!(folded(&doc.set_quote_folded(false)), None);
}

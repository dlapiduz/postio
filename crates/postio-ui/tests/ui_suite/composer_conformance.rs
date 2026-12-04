use postio_core::CommandId;
use postio_ui::editor::keys::key_edit;
use postio_ui::editor::session::EditorSession;
use postio_ui::keymap::Chord;
use serde::Deserialize;

pub const TABLE: &str = include_str!("../data/composer-conformance.toml");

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

fn play(case: &Case) -> String {
    let mut session = EditorSession::new();
    session.load(postio_body::parse(
        case.start.as_deref().unwrap_or("<p></p>"),
    ));
    let end = session.text().chars().count() as u32;
    session.select(end, end);
    for (now, step) in case.steps.iter().enumerate() {
        let now = now as u64;
        match step {
            Step::Text(text) => session.typed(text, now),
            Step::Key(key) => {
                let chord: Chord = key.parse().unwrap_or_else(|_| panic!("{key}: not a chord"));
                let edit = key_edit(&chord).unwrap_or_else(|| panic!("{key}: not an editing key"));
                session.key(edit, now);
            }
            Step::Command(id) => {
                let id: CommandId = id.parse().unwrap_or_else(|_| panic!("{id}: no command"));
                assert!(session.command(id, now), "{id}: not a composer edit");
            }
            Step::Mark(text) => session.set_preedit(Some(text)),
            Step::Commit(text) => session.commit_preedit(text, now),
        }
    }
    session.document().to_html()
}

#[test]
fn every_script_in_the_conformance_table_leaves_its_draft() {
    let table: Table = toml::from_str(TABLE).expect("the table parses");
    assert!(!table.case.is_empty());
    let failures: Vec<String> = table
        .case
        .iter()
        .filter_map(|case| {
            let made = play(case);
            (made != case.expect)
                .then(|| format!("{}:\n  made   {made}\n  wanted {}", case.name, case.expect))
        })
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

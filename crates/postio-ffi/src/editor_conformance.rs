use serde::Deserialize;

const TABLE: &str = include_str!("../../postio-ui/tests/data/composer-conformance.toml");

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ConformanceCaseFfi {
    pub name: String,
    pub start: String,
    pub steps: Vec<ConformanceStepFfi>,
    pub expect: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, uniffi::Enum)]
#[serde(rename_all = "lowercase")]
pub enum ConformanceStepFfi {
    Text(String),
    Key(String),
    Command(String),
    Mark(String),
    Commit(String),
}

#[derive(Deserialize)]
struct Table {
    case: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    start: Option<String>,
    steps: Vec<ConformanceStepFfi>,
    expect: String,
}

#[uniffi::export]
pub fn composer_conformance_cases() -> Vec<ConformanceCaseFfi> {
    let table: Table = toml::from_str(TABLE).expect("the conformance table parses");
    table
        .case
        .into_iter()
        .map(|case| ConformanceCaseFfi {
            name: case.name,
            start: case.start.unwrap_or_else(|| "<p></p>".to_owned()),
            steps: case.steps,
            expect: case.expect,
        })
        .collect()
}

#[uniffi::export]
pub fn composer_conformance_written(html: String) -> String {
    postio_body::parse(&html).to_html()
}

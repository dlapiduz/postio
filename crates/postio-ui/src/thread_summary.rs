use postio_model::MessageId;
use postio_model::summary::{ThreadKind, ThreadStatement, ThreadSynopsis};

pub const WAITING: &str = "Summarising\u{2026}";

pub const SENT: &str = "What was sent to the model";
pub const NOTHING_SENT: &str = "Nothing has been sent to the model yet.";
pub const NOTHING: &str = "Nothing in this thread could be summarised with a quote to back it";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub heading: &'static str,
    pub lines: Vec<Line>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub index: u32,
    pub text: String,
    pub number: u32,
    pub message: MessageId,
}

const ORDER: [ThreadKind; 4] = [
    ThreadKind::Decided,
    ThreadKind::Open,
    ThreadKind::AskedOfYou,
    ThreadKind::Context,
];

pub fn ordered(synopsis: &ThreadSynopsis) -> Vec<&ThreadStatement> {
    ORDER
        .into_iter()
        .flat_map(|kind| synopsis.of_kind(kind))
        .collect()
}

pub fn sections(synopsis: &ThreadSynopsis) -> Vec<Section> {
    let mut index = 0;
    ORDER
        .into_iter()
        .filter_map(|kind| {
            let lines: Vec<Line> = synopsis
                .of_kind(kind)
                .map(|statement| {
                    let line = Line {
                        index,
                        text: statement.text.clone(),
                        number: statement.reference.number,
                        message: statement.reference.message,
                    };
                    index += 1;
                    line
                })
                .collect();
            (!lines.is_empty()).then_some(Section {
                heading: kind.heading(),
                lines,
            })
        })
        .collect()
}

pub fn footer(model: &str, synopsis: &ThreadSynopsis) -> String {
    format!(
        "Written by {model} on this computer \u{b7} {}",
        synopsis.coverage()
    )
}

pub fn catch_up_footer(model: &str, since: &str, covered: u32, total: u32) -> String {
    let coverage = match total {
        1 => "The 1 thread".to_owned(),
        _ if covered >= total => format!("All {total} threads"),
        _ => format!("From {covered} of {total} threads"),
    };
    format!("Written by {model} on this computer \u{b7} Since {since} \u{b7} {coverage}")
}

pub fn nothing_new(since: &str) -> String {
    format!("Nothing new since {since}")
}

pub fn not_answering(at: &str) -> String {
    match at.strip_prefix("this ") {
        Some(place) => format!("Your model on this {place} isn't answering"),
        None => format!("Your model at {at} isn't answering"),
    }
}

pub fn reference_line(number: u32, sender: Option<&str>, when: Option<&str>) -> String {
    let who: Vec<&str> = [sender, when].into_iter().flatten().collect();
    if who.is_empty() {
        format!("[{number}]")
    } else {
        format!("[{number}] {}", who.join(" \u{b7} "))
    }
}

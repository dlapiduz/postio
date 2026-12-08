use postio_model::MessageId;
use postio_model::listing::MessageSummary;

pub const HEADING: &str = "Earlier about this";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EarlierRow {
    pub message: MessageId,
    pub subject: String,
    pub from: String,
    pub when: String,
    pub count: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EarlierView {
    pub heading: &'static str,
    pub rows: Vec<EarlierRow>,
}

/// `None` when nothing is near: the section is then not drawn at all.
pub fn view(found: &[MessageSummary], now: jiff::ZonedDateTime) -> Option<EarlierView> {
    if found.is_empty() {
        return None;
    }
    let mut newest_first: Vec<&MessageSummary> = found.iter().collect();
    newest_first.sort_by_key(|message| std::cmp::Reverse(message.received_at));
    let rows = newest_first
        .into_iter()
        .map(|message| EarlierRow {
            message: message.id,
            subject: message
                .subject
                .clone()
                .filter(|subject| !subject.trim().is_empty())
                .unwrap_or_else(|| "(no subject)".to_owned()),
            from: message
                .from
                .as_ref()
                .map(|from| from.display().to_owned())
                .unwrap_or_default(),
            when: crate::focus_row::message_date(message.received_at, now.clone()),
            count: crate::focus_row::count_badge(message.thread_count),
        })
        .collect();
    Some(EarlierView {
        heading: HEADING,
        rows,
    })
}

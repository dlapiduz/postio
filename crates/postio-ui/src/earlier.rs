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

impl EarlierRow {
    pub fn line(&self) -> String {
        let count = self
            .count
            .as_deref()
            .map_or_else(String::new, |count| format!(" ({count})"));
        format!(
            "{}{count} \u{b7} {} \u{b7} {}",
            self.subject, self.from, self.when
        )
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn row(count: Option<&str>) -> EarlierRow {
        EarlierRow {
            message: MessageId::new(7),
            subject: "Harbor lease renewal".to_owned(),
            from: "Tove Lindqvist".to_owned(),
            when: "Mar 3".to_owned(),
            count: count.map(str::to_owned),
        }
    }

    #[test]
    fn a_row_is_one_line_of_subject_sender_and_when_with_its_count_when_it_has_one() {
        assert_eq!(
            row(None).line(),
            "Harbor lease renewal \u{b7} Tove Lindqvist \u{b7} Mar 3"
        );
        assert_eq!(
            row(Some("4")).line(),
            "Harbor lease renewal (4) \u{b7} Tove Lindqvist \u{b7} Mar 3"
        );
    }
}

//! Threads in Focus's list: a thread row and its children cross with the words they draw, composed
//! by `postio_ui`; ids as `i64`.

ffi_enum! {
    pub enum ChevronFfi from postio_ui::focus_row::Chevron {
        Collapsed,
        Expanded,
    }
}

ffi_record! {
    pub struct ThreadRowFfi from &postio_ui::focus_row::ThreadRowView {
        /// "Lena, Ben, Ana, you".
        pub participants: String => clone,
        pub count: Option<String> => clone,
        /// "Ben: Looks good...".
        pub latest_line: String => clone,
        /// "2 new".
        pub new: Option<String> => clone,
        /// The gutter's chevron; `None` for a thread of one.
        pub chevron: Option<ChevronFfi> => opt,
        /// "muted · 1" on a muted thread.
        pub muted_badge: Option<String> => clone,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ChildHintFfi {
    pub keys: Vec<String>,
    /// What they act on: "this one".
    pub label: String,
}

ffi_record! {
    pub struct ChildRowFfi from (view: &postio_ui::thread_list::ChildRowView) {
        pub initials: String => clone,
        /// "Ben Ortiz", "You", or "Draft - you".
        pub sender: String => clone,
        /// Unread: drawn bold, with an accent dot.
        pub bold: bool,
        /// "to Ana" for a reply to an older message; "not sent" on a draft.
        pub tag: Option<String> => clone,
        pub line: String => clone,
        pub placeholder: bool,
        pub attachment: bool,
        pub time: String => clone,
        pub draft: bool,
        pub hint: Option<ChildHintFfi> = view.focused_hint.as_ref().map(|hint| ChildHintFfi {
            keys: hint.keys.clone(),
            label: hint.label.clone(),
        }),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FooterKeyFfi {
    pub cap: String,
    /// What it does: "reply to this".
    pub label: String,
}

ffi_record! {
    pub struct FooterViewFfi from (view: postio_ui::scope::FooterView) {
        /// "Message 4 of 6 · Ben Adeyemi".
        pub title: String,
        pub keys: Vec<FooterKeyFfi> = view
            .keys
            .into_iter()
            .map(|(cap, label)| FooterKeyFfi { cap, label })
            .collect(),
        /// The right-hand sentence, none on a row that stands for one message.
        pub note: Option<String>,
    }
}

use crate::RunFfi;

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum ResultChildFfi {
    Match {
        message: i64,
        number: u32,
        /// "message 5", "message 5 · file".
        tag: String,
        /// The words around the match, the matched ones marked; empty
        /// while no passage is cut.
        passage: Vec<RunFfi>,
        /// Who wrote it: "Tomás Reyes", "You".
        sender: String,
        initials: String,
        time: String,
    },
    Gap {
        /// "Message 4 doesn't match · Ben, 16 Sep".
        text: String,
    },
}

ffi_record! {
    pub struct ResultSpliceFfi from &postio_focus::ResultSplice {
        pub anchor: u64,
        pub children: Vec<ResultChildFfi> => vec_ref,
        pub focused: Option<u32>,
    }
}

ffi_record! {
    pub struct MatchBannerFfi from postio_ui::thread_bar::MatchBannerView {
        /// "‘rate limit headers’ · match 1 of 3 in this thread (messages 3, 5 and 6)".
        pub text: String,
        pub next: String,
        pub next_key: Option<String>,
        pub back: String,
        pub back_key: Option<String>,
    }
}

/// `passage` as runs: the byte ranges it names marked, an ellipsis where
/// text was cut.
fn passage_runs(passage: &postio_search::passage::Passage) -> Vec<RunFfi> {
    let plain = |text: &str| RunFfi {
        text: text.to_owned(),
        highlighted: false,
        style: crate::RunStyleFfi::Plain,
    };
    let mut runs = Vec::new();
    if passage.elided_start {
        runs.push(plain("\u{2026}"));
    }
    let text = &passage.text;
    let mut at = 0;
    for range in &passage.ranges {
        let (start, end) = (range.start, range.end);
        if start < at
            || end > text.len()
            || !text.is_char_boundary(start)
            || !text.is_char_boundary(end)
        {
            continue;
        }
        if start > at {
            runs.push(plain(&text[at..start]));
        }
        runs.push(RunFfi {
            highlighted: true,
            ..plain(&text[start..end])
        });
        at = end;
    }
    if at < text.len() {
        runs.push(plain(&text[at..]));
    }
    if passage.elided_end {
        runs.push(plain("\u{2026}"));
    }
    runs
}

impl From<&postio_ui::search_view::ResultChild> for ResultChildFfi {
    fn from(child: &postio_ui::search_view::ResultChild) -> Self {
        match child {
            postio_ui::search_view::ResultChild::Match {
                message,
                number,
                tag,
                passage,
                sender,
                initials,
                time,
            } => ResultChildFfi::Match {
                sender: sender.clone(),
                initials: initials.clone(),
                time: time.clone(),
                message: message.get(),
                number: *number,
                tag: tag.clone(),
                passage: passage.as_ref().map(passage_runs).unwrap_or_default(),
            },
            gap @ postio_ui::search_view::ResultChild::Gap { .. } => ResultChildFfi::Gap {
                text: postio_ui::search_view::gap_line(gap),
            },
        }
    }
}

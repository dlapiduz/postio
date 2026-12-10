use crate::focus_surfaces::FocusHintFfi;

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TodayScreenFfi {
    pub title: String,
    pub parts: Vec<TodayPartFfi>,
    /// `false` until the first read: an empty part shows its sentence only once it is known.
    pub loaded: bool,
    pub footer: Vec<FocusHintFfi>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TodayPartFfi {
    pub title: String,
    pub note: String,
    pub rows: Vec<TodayRowFfi>,
    pub empty: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TodayRowFfi {
    /// Counted down every part, as `focus_today_point` takes it.
    pub index: u32,
    pub title: String,
    pub detail: String,
    pub why: Option<String>,
    pub cursor: bool,
    pub accessible: String,
}

impl From<postio_ui::today::TodayScreen> for TodayScreenFfi {
    fn from(screen: postio_ui::today::TodayScreen) -> Self {
        let mut index = 0u32;
        let parts = screen
            .parts
            .into_iter()
            .map(|part| TodayPartFfi {
                title: part.kind.title().to_owned(),
                empty: part.empty.to_owned(),
                note: part.note,
                rows: part
                    .rows
                    .into_iter()
                    .map(|row| {
                        index += 1;
                        TodayRowFfi {
                            index: index - 1,
                            detail: row.detail_line(),
                            accessible: row.accessible(),
                            title: row.title,
                            why: row.why,
                            cursor: row.cursor,
                        }
                    })
                    .collect(),
            })
            .collect();
        TodayScreenFfi {
            title: postio_ui::today::TITLE.to_owned(),
            parts,
            loaded: screen.loaded,
            footer: screen.footer.into_iter().map(Into::into).collect(),
        }
    }
}

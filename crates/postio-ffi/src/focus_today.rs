use crate::focus_surfaces::FocusHintFfi;

macro_rules! ffi_enum {
    (pub enum $ffi:ident => $src:path { $($variant:ident),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
        pub enum $ffi {
            $($variant,)+
        }

        impl From<$src> for $ffi {
            fn from(value: $src) -> Self {
                match value {
                    $(<$src>::$variant => Self::$variant,)+
                }
            }
        }
    };
}

ffi_enum!(pub enum TodayPartKindFfi => postio_ui::today::PartKind {
    CatchUp,
    NeedsYou,
    Calendar,
    OnTheWay,
    BillsDue,
    FollowUps,
    ComingUp,
});

ffi_enum!(pub enum TodayColumnFfi => postio_ui::today::PartColumn {
    Primary,
    Secondary,
});

ffi_enum!(pub enum TodayBadgeToneFfi => postio_ui::today::BadgeTone {
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
});

ffi_enum!(pub enum TodayGlanceKindFfi => postio_ui::today::GlanceKind {
    Calendar,
    Flight,
    Package,
    Bill,
    NeedsYou,
    FollowUp,
});

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TodayBadgeFfi {
    pub label: String,
    pub tone: TodayBadgeToneFfi,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TodayGlanceChipFfi {
    pub kind: TodayGlanceKindFfi,
    pub label: String,
    pub tone: TodayBadgeToneFfi,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TodayHeaderFfi {
    pub date_line: String,
    pub summary: String,
    pub glance: Vec<TodayGlanceChipFfi>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TodayScreenFfi {
    pub title: String,
    pub header: TodayHeaderFfi,
    pub parts: Vec<TodayPartFfi>,
    /// `false` until the first read: an empty part shows its sentence only once it is known.
    pub loaded: bool,
    pub footer: Vec<FocusHintFfi>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TodayPartFfi {
    pub kind: TodayPartKindFfi,
    pub column: TodayColumnFfi,
    pub title: String,
    pub subtitle: String,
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
    pub badge: Option<TodayBadgeFfi>,
    pub meta: String,
    pub accent_color: Option<String>,
    pub progress: Option<u8>,
}

impl From<postio_ui::today::TodayScreen> for TodayScreenFfi {
    fn from(screen: postio_ui::today::TodayScreen) -> Self {
        let mut index = 0u32;
        let parts = screen
            .parts
            .into_iter()
            .map(|part| TodayPartFfi {
                kind: part.kind.into(),
                column: part.column.into(),
                title: part.kind.title().to_owned(),
                subtitle: part.subtitle,
                empty: part.empty.to_owned(),
                note: part.note,
                rows: part
                    .rows
                    .into_iter()
                    .map(|row| {
                        index += 1;
                        let detail = row.detail_line();
                        let accessible = row.accessible();
                        TodayRowFfi {
                            index: index - 1,
                            detail,
                            accessible,
                            title: row.title,
                            why: row.why,
                            cursor: row.cursor,
                            badge: row.badge.map(|badge| TodayBadgeFfi {
                                label: badge.label,
                                tone: badge.tone.into(),
                            }),
                            meta: row.meta,
                            accent_color: row.accent_color,
                            progress: row.progress,
                        }
                    })
                    .collect(),
            })
            .collect();
        TodayScreenFfi {
            title: postio_ui::today::TITLE.to_owned(),
            header: TodayHeaderFfi {
                date_line: screen.header.date_line,
                summary: screen.header.summary,
                glance: screen
                    .header
                    .glance
                    .into_iter()
                    .map(|chip| TodayGlanceChipFfi {
                        kind: chip.kind.into(),
                        label: chip.label,
                        tone: chip.tone.into(),
                    })
                    .collect(),
            },
            parts,
            loaded: screen.loaded,
            footer: screen.footer.into_iter().map(Into::into).collect(),
        }
    }
}

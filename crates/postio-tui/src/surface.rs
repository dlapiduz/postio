//! What a click on one of Focus's surfaces lands on, recorded by each surface as it draws.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    FilteredTab,
    FilteredRow,
    ConfirmCancel,
    ConfirmYes,
    DigestTab,
    DigestRow,
    DigestReference,
    RuleRow,
    RemoveCancel,
    RemoveConfirm,
    RuleField,
    RuleCancel,
    RuleCreate,
    CaptureMode,
    CapturePick,
    CaptureProject,
    CaptureText,
    CaptureCancel,
    ThreadChip,
    ForwardCard,
    SuggestionChoice,
    CalendarRow,
    TodayRow,
    ProposalButton,
}

#[derive(Debug, Default)]
pub struct Surfaces {
    pub filtered: Option<crate::filtered::Filtered>,
    pub confirm: Option<postio_focus::Confirm>,
    pub proposal: Option<postio_ui::proposal::ReviewView>,
    pub proposals_waiting: Option<String>,
    pub digest: Option<crate::digest::Window>,
    pub rules: Option<crate::rules::Rules>,
    pub rule: Option<crate::rule_dialog::Form>,
    pub capture: Option<crate::capture::Sheet>,
    pub calendar: Option<Box<postio_focus::CalendarView>>,
    pub today: Option<Box<postio_ui::today::TodayScreen>>,
    pub editor_field: usize,
}

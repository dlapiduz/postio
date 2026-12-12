//! Filtered, the digest window, the rule sheet and capture. The controller (`postio_focus`) decides
//! what each holds and does; the Mac draws each as a whole view and reports clicks, typed text and
//! chosen days. Keys are commands `key` resolves.

use crate::session::{Session, SessionError, blocking};

ffi_record! {
    pub struct FocusHintFfi from (hint: postio_ui::hints::Hint) {
        pub key: String,
        /// "restore + never filter sender".
        pub label: String,
        /// The one command the key runs, so the hint can be pressed; `None` for a pair or a run.
        #[uniffi(default = None)]
        pub command: Option<String> = hint.command.map(|command| command.as_str().to_owned()),
    }
}

ffi_record! {
    pub struct FilteredViewFfi from postio_focus::FilteredView {
        pub title: String,
        /// "Archived automatically · newest first".
        pub subtitle: String,
        /// Right of the tabs: "Nothing here is deleted automatically · …" (C4).
        pub note: String,
        /// "Sweep the inbox…": a click is `invoke("sweep_inbox")`.
        pub sweep: String,
        pub sweep_key: Option<String>,
        /// The focused row's button: a click is `invoke("restore_filtered")`.
        pub restore: String,
        pub restore_key: Option<String>,
        /// The tabs, `1` to `7`: a click is `invoke("filtered_tab_<n>")`.
        pub tabs: Vec<FilteredTabFfi> => vec,
        pub rows: Vec<FilteredLineFfi> => vec,
        pub focused: Option<u32>,
        /// Whether there may be more: `focus_filtered_more()` at the end.
        pub more: bool,
        pub footer: Vec<FocusHintFfi> => vec,
        pub bar: Option<FilteredBarFfi> => opt,
        pub empty: Option<String>,
        /// The thread open under one of the rows, when one is; `focused` then
        /// counts its children.
        pub expanded: Option<FilteredSpliceFfi> => opt,
    }
}

ffi_record! {
    pub struct FilteredSpliceFfi from postio_focus::FilteredSplice {
        pub anchor: u32,
        /// One per message, oldest first, then the unsent reply.
        pub children: Vec<crate::ChildRowFfi> => vec_ref,
    }
}

ffi_record! {
    /// The bar over Filtered while anything is selected. A verb's press is `invoke(command)`.
    pub struct FilteredBarFfi from postio_focus::FilteredBar {
        pub summary: String,
        /// The verbs, the first the one a selection is usually for.
        pub actions: Vec<FilteredBarActionFfi> => vec,
        /// "x toggle", "J/K extend", "Esc clear".
        pub hints: Vec<FocusHintFfi> => vec,
    }
}

ffi_record! {
    pub struct FilteredBarActionFfi from postio_focus::FilteredBarAction {
        /// The registry id a press invokes: "restore_filtered".
        pub command: String => string,
        pub label: String,
        pub key: Option<String>,
        pub primary: bool,
    }
}

ffi_record! {
    pub struct FilteredTabFfi from postio_focus::FilteredTab {
        pub name: String,
        pub count: u32,
        pub key: Option<String>,
        pub on: bool,
    }
}

ffi_record! {
    pub struct FilteredLineFfi from postio_focus::FilteredLine {
        pub message: i64 => id,
        pub sender: String,
        pub subject: String,
        pub preview: Option<String>,
        /// The reason pill: "notification · Forge".
        pub pill: String,
        pub time: String,
        /// The day heading above it, on the first row of each day.
        pub heading: Option<String>,
        pub selected: bool,
        /// How many messages its conversation holds; more than one opens in
        /// place (`invoke("expand_thread")`).
        pub messages: u32,
    }
}

ffi_enum! {
    pub enum DigestPageFfi from postio_focus::DigestPage {
        Summary,
        List,
        Email,
    }
}

ffi_record! {
    pub struct DigestViewFfi from postio_focus::DigestView {
        pub delivery: i64 => id,
        pub page: DigestPageFfi => into,
        /// "Weekly · Newsletters"; the email's subject on the email page.
        pub title: String,
        /// "14 messages from 6 senders · came due today 16:00"; "Source 2 of
        /// 14" on the email page.
        pub subtitle: String,
        /// "Archive all 14": a click is `invoke("archive")`.
        pub archive: String,
        pub archive_key: Option<String>,
        /// "Weekly, Sunday 09:00 · Edit rule and cadence": a click is
        /// `invoke("digest_rule")`.
        pub rule_line: String,
        pub rule_key: Option<String>,
        pub tabs: bool,
        pub list_tab: String,
        /// The key that switches: a click on a tab is `invoke("toggle_digest_summary")`.
        pub tab_key: Option<String>,
        pub rows: Vec<DigestLineFfi> => vec,
        /// Its row with the keyboard: what `D` and `U` act on.
        pub focused: Option<u32>,
        pub topics: Vec<DigestTopicFfi> => vec,
        /// The focused reference, in reading order (`DigestStatementFfi.index`).
        pub focused_reference: Option<u32>,
        pub card: Option<DigestCardFfi> => opt,
        pub footer: Option<String>,
        /// The email on the email page: draw `reader_document(email.message)`
        /// in the window, the banner over it, `excerpt` highlighted.
        pub email: Option<DigestEmailFfi> => opt,
        /// The email page's "‹ Summary" (or "‹ 3 messages"): a click is
        /// `invoke("back")`.
        pub back: String,
        pub back_key: Option<String>,
        /// Whether what it holds is still being read.
        pub loading: bool,
    }
}

ffi_record! {
    pub struct DigestLineFfi from postio_focus::DigestLine {
        pub message: i64 => id,
        pub sender: String,
        pub subject: String,
        pub preview: Option<String>,
        pub time: String,
    }
}

ffi_record! {
    pub struct DigestTopicFfi from postio_focus::DigestTopic {
        /// "Rates · 3 statements from 2 messages".
        pub heading: String,
        pub statements: Vec<DigestStatementFfi> => vec,
    }
}

ffi_record! {
    pub struct DigestStatementFfi from postio_focus::DigestStatement {
        /// Its place among every statement: what `focus_digest_reference`
        /// takes, and `focused_reference` names.
        pub index: u32,
        /// Plain text, never markup (FR-174).
        pub text: String,
        pub number: u32,
        pub message: i64 => id,
    }
}

ffi_record! {
    pub struct DigestCardFfi from postio_focus::DigestCard {
        /// "Reference 3 · Ada Moreno · The rate decision".
        pub title: String,
        /// "open the full email".
        pub hint: String,
        pub key: Option<String>,
    }
}

ffi_record! {
    pub struct DigestEmailFfi from postio_focus::DigestEmail {
        pub message: i64 => id,
        /// The reference that cites it, when one does.
        pub number: Option<u32>,
        pub excerpt: Option<String>,
        pub banner: Option<String>,
    }
}

ffi_record! {
    pub struct ConfirmFfi from postio_focus::Confirm {
        /// What `focus_confirmed` names it by.
        pub token: u64,
        pub heading: String,
        pub body: String,
        pub confirm: String,
        /// Draw the button as destructive rather than as the default.
        pub destructive: bool,
    }
}

ffi_record! {
    pub struct RuleScheduleFfi from postio_focus::RuleSchedule {
        /// Index into `RuleViewFfi.cadences`.
        pub cadence: u32 => as_u32,
        /// Index into `RuleViewFfi.weekdays`, for a weekly rule.
        pub weekday: u32 => as_u32,
        /// The day of the month from 0, for a monthly rule (0 to 27).
        pub month_day: u32 => as_u32,
        /// The time, 24-hour "HH:MM".
        pub at: String,
    }
}

impl From<RuleScheduleFfi> for postio_focus::RuleSchedule {
    fn from(schedule: RuleScheduleFfi) -> Self {
        postio_focus::RuleSchedule {
            cadence: schedule.cadence as usize,
            weekday: schedule.weekday as usize,
            month_day: schedule.month_day as usize,
            at: schedule.at,
        }
    }
}

ffi_record! {
    pub struct RuleViewFfi from postio_focus::RuleView {
        /// "Digest this sender", "Digest rule · Newsletters".
        pub heading: String,
        pub from_label: String,
        /// The senders, as a plain line; `None` once the query field is up.
        pub from: Option<String>,
        /// The query field's text while it is up: set the field from it only
        /// when it differs.
        pub query: Option<String>,
        pub placeholder: String,
        /// "Match a list or a search instead…": a click is `focus_rule_match_instead()`.
        pub match_instead: Option<String>,
        /// "Digest mail like this": a click is `focus_rule_like_this()`.
        pub like_this: Option<String>,
        pub deliver_label: String,
        pub schedule: RuleScheduleFfi => into,
        pub cadences: Vec<String>,
        pub weekdays: Vec<String>,
        pub note: String,
        /// "Create" or "Save": a click is `focus_rule_create()`.
        pub create: String,
        pub create_key: Option<String>,
        /// "Would have caught 9 messages in the last 90 days", once read.
        pub preview_heading: Option<String>,
        pub preview: Vec<RulePreviewLineFfi> => vec,
        pub more: Option<String>,
        /// Why the rule cannot be written as it stands.
        pub error: Option<String>,
    }
}

ffi_record! {
    pub struct RulePreviewLineFfi from postio_focus::RulePreviewLine {
        pub subject: String,
        /// "Today", "Tue", "12 Sep".
        pub day: String,
    }
}

ffi_enum! {
    pub enum CaptureModeFfi from postio_focus::CaptureMode {
        Task,
        Note,
    }
}

ffi_record! {
    pub struct CapturePickFfi from (pick: postio_focus::CapturePick) {
        /// "Today", "Mon", "None".
        pub words: String,
        /// The day, "YYYY-MM-DD"; `None` for no due day.
        pub day: Option<String> = pick.day.map(day),
    }
}

ffi_record! {
    pub struct CaptureProjectFfi from postio_focus::CaptureProject {
        /// What `focus_capture_project` takes.
        pub token: u64,
        /// Its name, or "Inbox".
        pub name: String,
        pub note: String,
        /// "3 open".
        pub open: String,
        pub chosen: bool,
    }
}

ffi_record! {
    pub struct CaptureViewFfi from (view: postio_focus::CaptureView) {
        /// Task or note: the segmented control, whose clicks are
        /// `invoke("capture_task")` and `invoke("capture_note")`.
        pub mode: CaptureModeFfi => into,
        /// "From Ada · Quarterly review · Mon".
        pub from: String,
        pub field: String,
        /// The text, verbatim: set the field from it only when it differs.
        pub text: String,
        pub subject_key: Option<String>,
        pub has_due: bool,
        pub due: Option<String> = view.due.map(day),
        /// "Friday, 2 October 2026", "No due date".
        pub due_label: String,
        /// The quick picks: a click is `focus_capture_due(pick.day)`.
        pub picks: Vec<CapturePickFfi> => vec,
        /// "Project · suggested: the subject names Review".
        pub project_title: String,
        pub project: String,
        pub project_note: String,
        /// `⌘P`'s keycap: `invoke("capture_change_project")` opens the list.
        pub project_key: Option<String>,
        pub projects_open: bool,
        pub filter: String,
        /// The projects the filter lets through, then the Inbox.
        pub projects: Vec<CaptureProjectFfi> => vec,
        /// "This exact line will be appended".
        pub preview_title: String,
        pub preview: String,
        pub footnote: String,
        /// "Add task", "Add note": a click is `invoke("capture_write")`.
        pub button: String,
        pub button_key: Option<String>,
        /// Why the vault could not be read or written.
        pub error: Option<String>,
    }
}

/// A day, as it crosses: "YYYY-MM-DD".
fn day(day: jiff::civil::Date) -> String {
    day.strftime("%Y-%m-%d").to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DigestSummaryFfi {
    pub statements: Vec<SummaryStatementFfi>,
    pub messages: u32,
    pub senders: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SummaryStatementFfi {
    pub topic: String,
    pub text: String,
    pub number: u32,
    pub message: i64,
    pub excerpt: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct VaultProjectFfi {
    pub name: String,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct VaultPictureFfi {
    pub projects: Vec<VaultProjectFfi>,
    pub suggested: Option<VaultProjectFfi>,
    pub tasks_note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CapturedFfi {
    pub note: String,
    pub line: String,
}

fn project_ffi(project: postio_vault::Project) -> VaultProjectFfi {
    VaultProjectFfi {
        name: project.name,
        note: project.note.display().to_string(),
    }
}

fn unavailable(message: impl ToString) -> SessionError {
    SessionError::StoreUnavailable {
        message: message.to_string(),
    }
}

#[uniffi::export]
impl Session {
    pub fn focus_filtered_point(&self, index: u32) {
        self.focus_driver()
            .input(postio_focus::Input::FilteredPoint(index));
    }

    /// A modified click on Filtered's row at `position`: `range` when Shift was held, a toggle for
    /// the platform's toggle modifier.
    pub fn focus_filtered_pick(&self, position: u32, range: bool) {
        self.focus_driver()
            .input(postio_focus::Input::FilteredPick { position, range });
    }

    pub fn focus_filtered_more(&self) {
        self.focus_driver().input(postio_focus::Input::FilteredMore);
    }

    pub fn focus_digest_point(&self, index: u32) {
        self.focus_driver()
            .input(postio_focus::Input::DigestPoint(index));
    }

    pub fn focus_digest_reference(&self, index: u32) {
        self.focus_driver()
            .input(postio_focus::Input::DigestReference(index));
    }

    /// Yes, to the `FocusConfirm` with `token`. A no is nothing.
    pub fn focus_confirmed(&self, token: u64) {
        self.focus_driver()
            .input(postio_focus::Input::Confirmed(token));
    }

    pub fn focus_rule_query(&self, text: String) {
        self.focus_driver()
            .input(postio_focus::Input::RuleQuery { text });
    }

    pub fn focus_rule_match_instead(&self) {
        self.focus_driver()
            .input(postio_focus::Input::RuleMatchInstead);
    }

    pub fn focus_rule_like_this(&self) {
        self.focus_driver().input(postio_focus::Input::RuleLikeThis);
    }

    pub fn focus_rule_schedule(&self, schedule: RuleScheduleFfi) {
        self.focus_driver()
            .input(postio_focus::Input::RuleSchedule(schedule.into()));
    }

    /// Create (or Save): write the rule. The sheet closes on
    /// `FocusCloseSurface { kind: Dialog }` once it is written, or redraws
    /// with its `error`.
    pub fn focus_rule_create(&self) {
        self.focus_driver().input(postio_focus::Input::RuleCreate);
    }

    pub fn focus_capture_typed(&self, text: String) {
        self.focus_driver()
            .input(postio_focus::Input::CaptureTyped { text });
    }

    /// A quick pick: the due day, "YYYY-MM-DD", or `None` for none. A day
    /// that does not read is none.
    pub fn focus_capture_due(&self, day: Option<String>) {
        let due = day.and_then(|day| jiff::civil::Date::strptime("%Y-%m-%d", &day).ok());
        self.focus_driver()
            .input(postio_focus::Input::CaptureDue(due));
    }

    pub fn focus_capture_filter(&self, text: String) {
        self.focus_driver()
            .input(postio_focus::Input::CaptureFilter { text });
    }

    pub fn focus_capture_project(&self, token: u64) {
        self.focus_driver()
            .input(postio_focus::Input::CaptureProject(token));
    }

    /// Open the message a `postio://` link names, as `FocusOpenMessage`;
    /// or a `FocusToast` saying `link_unknown()` or `link_gone()`.
    pub fn focus_open_link(&self, uri: String) {
        self.focus_driver()
            .input(postio_focus::Input::OpenLink(uri));
    }

    /// `delivery`'s summary as the host reads it back, or `None` when none is written or left to
    /// show. Blocks: call it off the main actor.
    pub fn digest_summary(&self, delivery: i64) -> Result<Option<DigestSummaryFfi>, SessionError> {
        let client = self
            .client()
            .ok_or_else(|| unavailable("The store is closed."))?;
        let summary = blocking(client.digest_summary(postio_model::DeliveryId::new(delivery)))
            .map_err(unavailable)?;
        Ok(summary.map(|summary| DigestSummaryFfi {
            statements: summary
                .statements
                .into_iter()
                .map(|statement| SummaryStatementFfi {
                    topic: statement.topic,
                    text: statement.text,
                    number: statement.reference.number,
                    message: statement.reference.message.get(),
                    excerpt: statement.reference.excerpt,
                })
                .collect(),
            messages: summary.messages,
            senders: summary.senders,
        }))
    }

    /// What capture needs of the vault for a message with `subject`. Fails with the host's sentence
    /// naming `[focus.vault]` when none is configured. Blocks.
    pub fn vault(&self, subject: String) -> Result<VaultPictureFfi, SessionError> {
        let client = self
            .client()
            .ok_or_else(|| unavailable("The store is closed."))?;
        let picture = blocking(client.vault(&subject)).map_err(unavailable)?;
        Ok(VaultPictureFfi {
            projects: picture.projects.into_iter().map(project_ffi).collect(),
            suggested: picture
                .suggestion
                .map(|suggestion| project_ffi(suggestion.project)),
            tasks_note: picture.tasks_note.display().to_string(),
        })
    }

    /// Append a task to `project`'s note, or to the tasks note with none: the exact line, the
    /// message's `postio://` link before the due day. `due` is "YYYY-MM-DD". Blocks.
    pub fn capture_task(
        &self,
        project: Option<VaultProjectFfi>,
        text: String,
        message: i64,
        due: Option<String>,
    ) -> Result<CapturedFfi, SessionError> {
        let client = self
            .client()
            .ok_or_else(|| unavailable("The store is closed."))?;
        let task = postio_vault::Task {
            text,
            message: postio_model::MessageId::new(message),
            due: (due.and_then(|day| jiff::civil::Date::strptime("%Y-%m-%d", &day).ok())),
        };
        let project = project.map(|project| postio_vault::Project {
            name: project.name,
            note: project.note.into(),
        });
        let captured = blocking(client.capture_task(project, task)).map_err(unavailable)?;
        Ok(CapturedFfi {
            note: captured.note.display().to_string(),
            line: captured.line,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct FocusDigestGeometryFfi {
    pub window_width: i32,
    pub column_width: i32,
}

/// The digest's window beside a main window `main_width` wide: the message window's width, so a
/// reference opened inside it never resizes it, and the summary's column, `min(960, w − 80)`.
#[uniffi::export]
pub fn focus_digest_geometry(main_width: i32) -> FocusDigestGeometryFfi {
    let geometry =
        postio_ui::focus_dialog::Geometry::for_platform(postio_config::paths::Platform::Apple);
    let (window_width, _) = geometry.digest_size(main_width, 0);
    FocusDigestGeometryFfi {
        window_width,
        column_width: geometry
            .column_width(window_width, postio_body::treatment::Treatment::AppColours),
    }
}

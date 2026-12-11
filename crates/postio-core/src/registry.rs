//! The command registry: one table every surface derives from (keymap, palette, cheat sheet, menus,
//! key hints).
//!
//! Defaults follow Gmail's keys where Postio has the command (docs/PRODUCT.md §8); a destructive
//! command with no `Recovery` fails the tests.

use crate::action::ActionId;
use crate::command::CommandId;
use crate::context::{Context, ContextSet};
use crate::state::Scope;

use postio_config::paths::Platform;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Recovery {
    None,
    /// A command claiming this must be something `UndoStack` can hold: an `UndoKind` exists for it.
    Undo,
    /// For a send: opening the draft cancels it. Not the undo stack, whose ten-minute expiry would
    /// shadow the archive beneath it and answer `u` with "too late" (#1481).
    Window,
    Confirm,
}

/// Data on the row, not a `fn` pointer, so every surface evaluates it through `reachable_in` and it
/// can be tested and printed. A new one is a variant, a line in `Availability`, and an arm in
/// `met_by`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Requirement {
    SingleAccount,
    /// The window is on screen before the store is (#1114): a window with no store must not offer
    /// verbs that cannot run, and a key bound to one refuses out loud.
    StoreOpen,
    /// Only the terminal's composer has Markdown text and a preview; the desktop edits rich text in
    /// place.
    Terminal,
    /// A terminal draws text in its own font and colours, so zoom and darkening have nothing to act
    /// on.
    Graphical,
    /// Focus is the desktop app or the terminal. The one keymap reserves these keys in every app;
    /// only Focus offers them.
    Focus,
    Translator,
    ThreadSummary,
    CatchUp,
}

impl Requirement {
    pub const ALL: [Requirement; 8] = [
        Requirement::SingleAccount,
        Requirement::StoreOpen,
        Requirement::Terminal,
        Requirement::Graphical,
        Requirement::Focus,
        Requirement::Translator,
        Requirement::ThreadSummary,
        Requirement::CatchUp,
    ];

    const fn bit(self) -> u8 {
        1 << (self as u8)
    }

    /// App requirements are settled at startup; the rest change while it runs.
    pub const fn is_about_the_app(self) -> bool {
        matches!(
            self,
            Requirement::Terminal | Requirement::Graphical | Requirement::Focus
        )
    }
}

/// A set, not an `Option`: `Move` needs both a single account and an open store. A set rather than
/// a closure, as with `ContextSet`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RequirementSet(u8);

impl RequirementSet {
    pub const NONE: RequirementSet = RequirementSet(0);

    pub const fn from_slice(requirements: &[Requirement]) -> RequirementSet {
        let mut bits = 0u8;
        let mut index = 0;
        while index < requirements.len() {
            bits |= requirements[index].bit();
            index += 1;
        }
        RequirementSet(bits)
    }

    pub const fn contains(self, requirement: Requirement) -> bool {
        self.0 & requirement.bit() != 0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn met_by(self, state: Availability) -> bool {
        Requirement::ALL
            .iter()
            .all(|need| !self.contains(*need) || need.met_by(state))
    }

    /// Asked by the keymap, so a key kept for another app binds nothing here. State is not the
    /// keymap's to judge, so only the requirements about the app are asked.
    pub fn offered_by(self, frontend: Frontend) -> bool {
        let app = Availability {
            frontend,
            ..Availability::open(Scope::Unified)
        };
        self.iter()
            .filter(|need| need.is_about_the_app())
            .all(|need| need.met_by(app))
    }

    pub fn iter(self) -> impl Iterator<Item = Requirement> {
        Requirement::ALL
            .into_iter()
            .filter(move |need| self.contains(*need))
    }
}

/// Every app reads the one registry and keymap; what differs is which commands an app offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Frontend {
    Terminal,
    /// The Mac registers as this too.
    Focus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Availability {
    pub scope: Scope,
    /// `false` only between the first frame and the store landing (#1114).
    pub store_open: bool,
    pub frontend: Frontend,
    pub translator: bool,
    pub thread_summary: bool,
    pub catch_up: bool,
}

impl Availability {
    pub fn open(scope: Scope) -> Availability {
        Availability {
            scope,
            store_open: true,
            frontend: Frontend::Focus,
            translator: false,
            thread_summary: false,
            catch_up: false,
        }
    }
}

impl Requirement {
    pub fn met_by(self, state: Availability) -> bool {
        match self {
            Requirement::SingleAccount => state.scope.is_single_account(),
            Requirement::StoreOpen => state.store_open,
            Requirement::Terminal => state.frontend == Frontend::Terminal,
            Requirement::Graphical => state.frontend != Frontend::Terminal,
            Requirement::Focus => matches!(state.frontend, Frontend::Focus | Frontend::Terminal),
            Requirement::Translator => state.translator,
            Requirement::ThreadSummary => state.thread_summary,
            Requirement::CatchUp => state.catch_up,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandSpec {
    pub id: CommandId,
    pub title: &'static str,
    /// The built-in binding, in the untyped syntax the keymap resolver parses
    /// (`"a"`, `"A"`, `"ctrl+k"`, `"g g"`). Overridable via `[keys]`.
    pub default_binding: &'static str,
    /// Secondary bindings for the same command — the arrow keys beside `j`/`k`,
    /// `o` beside `Return`. Not overridable; `[keys]` replaces the primary.
    pub alternate_bindings: &'static [&'static str],
    pub contexts: ContextSet,
    pub destructive: bool,
    /// How the user gets back. Never [`Recovery::None`] when `destructive`.
    pub recovery: Recovery,
    /// Almost everything carries `StoreOpen`; `NONE` is the chrome, which means the same with an
    /// empty window as with a full one.
    pub requires: RequirementSet,
}

impl CommandSpec {
    pub fn available_in(&self, context: Context) -> bool {
        self.contexts.contains(context)
    }

    /// Every binding for this command, the default first.
    ///
    /// The cheat sheet shows the default; the resolver registers all of them.
    pub fn bindings(&self) -> impl Iterator<Item = &'static str> {
        std::iter::once(self.default_binding).chain(self.alternate_bindings.iter().copied())
    }
}

const fn ctx(contexts: &'static [Context]) -> ContextSet {
    ContextSet::from_slice(contexts)
}

const fn needs(requirements: &'static [Requirement]) -> RequirementSet {
    RequirementSet::from_slice(requirements)
}

const MAIL: RequirementSet = needs(&[Requirement::StoreOpen]);

const TERMINAL_MAIL: RequirementSet = needs(&[Requirement::StoreOpen, Requirement::Terminal]);
const GRAPHICAL_MAIL: RequirementSet = needs(&[Requirement::StoreOpen, Requirement::Graphical]);
/// Works on what only Postio Focus has. Every other app keeps the key free and offers nothing on
/// it.
const FOCUS_MAIL: RequirementSet = needs(&[Requirement::StoreOpen, Requirement::Focus]);
const FOCUS_GRAPHICAL_MAIL: RequirementSet = needs(&[
    Requirement::StoreOpen,
    Requirement::Focus,
    Requirement::Graphical,
]);

const TRANSLATOR_MAIL: RequirementSet = needs(&[
    Requirement::StoreOpen,
    Requirement::Focus,
    Requirement::Translator,
]);

const TRANSLATOR_COMPOSER: RequirementSet = needs(&[
    Requirement::StoreOpen,
    Requirement::Focus,
    Requirement::Graphical,
    Requirement::Translator,
]);

const CHROME: RequirementSet = RequirementSet::NONE;

const MESSAGE_SURFACES: &[Context] = &[Context::List, Context::Conversation, Context::Reader];
const SHEET_SURFACES: &[Context] = &[
    Context::List,
    Context::Conversation,
    Context::Reader,
    Context::Calendar,
    Context::CalendarWindow,
];
const CAPTURE_SURFACES: &[Context] = &[
    Context::List,
    Context::Conversation,
    Context::Reader,
    Context::Capture,
];
/// Reply, reply-all and forward must resolve while a draft is open, or the key is swallowed and
/// looks unbound (#426).
const REPLY_SURFACES: &[Context] = &[
    Context::List,
    Context::Conversation,
    Context::Reader,
    Context::Composer,
];
/// Where extending a row selection means something: `LIST_SURFACES` minus the conversation pane,
/// where `J`/`K` walk the thread's messages instead (#1007).
const SELECTION_SURFACES: &[Context] = &[Context::List, Context::Reader, Context::Search];

const LIST_SURFACES: &[Context] = &[
    Context::List,
    Context::Conversation,
    Context::Reader,
    Context::Search,
];

/// `LIST_SURFACES` plus the folder list: `g i` must work wherever the keyboard is. Not
/// `ContextSet::ANY`, since `g` is a letter in the composer.
const GO_SURFACES: &[Context] = &[
    Context::List,
    Context::Conversation,
    Context::Reader,
    Context::Search,
    Context::Sidebar,
    Context::Calendar,
    Context::CalendarWindow,
];

const CALENDAR: &[Context] = &[Context::Calendar, Context::CalendarWindow];

const SECTIONED: &[Context] = &[
    Context::List,
    Context::Conversation,
    Context::Reader,
    Context::Search,
    Context::Sidebar,
    Context::Results,
    Context::Contacts,
    Context::Calendar,
    Context::CalendarWindow,
];

const CONTACTS: &[Context] = &[Context::Contacts];

/// A row states only what differs; `id`, `title`, `default_binding` and `contexts` are always
/// written out.
const BASE: CommandSpec = CommandSpec {
    id: CommandId::NextMessage,
    title: "",
    default_binding: "",
    alternate_bindings: &[],
    contexts: ContextSet::ANY,
    destructive: false,
    recovery: Recovery::None,
    requires: MAIL,
};

macro_rules! cmd {
    ($id:ident, $title:expr, $key:expr, $contexts:expr $(, $field:ident: $value:expr)* $(,)?) => {
        CommandSpec {
            id: CommandId::$id,
            title: $title,
            default_binding: $key,
            contexts: $contexts,
            $($field: $value,)*
            ..BASE
        }
    };
}

#[allow(clippy::needless_update)]
static SPECS: &[CommandSpec] = &[
    cmd!(NextMessage, "Next message", "j", ctx(LIST_SURFACES).with(Context::Filtered).with(Context::Digest).with(Context::Results).with(Context::Contacts).with(Context::Outline).with(Context::Calendar).with(Context::CalendarWindow), alternate_bindings: &["Down"]),
    cmd!(PrevMessage, "Previous message", "k", ctx(LIST_SURFACES).with(Context::Filtered).with(Context::Digest).with(Context::Results).with(Context::Contacts).with(Context::Outline).with(Context::Calendar).with(Context::CalendarWindow), alternate_bindings: &["Up"]),
    // A binding string spells a sequence with a space between chords; `gg` would read as a key
    // named "gg".
    cmd!(
        FirstMessage,
        "First message",
        "g g",
        ctx(LIST_SURFACES)
            .with(Context::Results)
            .with(Context::Calendar)
            .with(Context::CalendarWindow)
    ),
    cmd!(
        LastMessage,
        "Last message",
        "G",
        ctx(LIST_SURFACES)
            .with(Context::Results)
            .with(Context::Calendar)
            .with(Context::CalendarWindow)
    ),
    // `Return` is what config.toml documents; `Right` belongs to `expand_thread` in Focus's
    // lists.
    cmd!(OpenMessage, "Open message", "Return", ctx(&[Context::List, Context::Conversation, Context::Search, Context::Reader]).with(Context::Filtered).with(Context::Digest).with(Context::Results).with(Context::Outline).with(Context::Calendar).with(Context::CalendarWindow), alternate_bindings: &["o"]),
    // Changing what an action would hit changes no durable state.
    cmd!(
        ToggleSelection,
        "Toggle selection",
        "x",
        ctx(LIST_SURFACES)
            .with(Context::Results)
            .with(Context::Filtered)
            .with(Context::Contacts)
    ),
    // No conversation: inside the pane `J`/`K` walk one thread's messages (#1007).
    cmd!(ExtendSelectionDown, "Extend selection down", "J", ctx(SELECTION_SURFACES).with(Context::Filtered).with(Context::Contacts), alternate_bindings: &["shift+Down"]),
    cmd!(ExtendSelectionUp, "Extend selection up", "K", ctx(SELECTION_SURFACES).with(Context::Filtered).with(Context::Contacts), alternate_bindings: &["shift+Up"]),
    // `mod+a` stays for the hand that reaches for it from other applications.
    cmd!(SelectAll, "Select all", "* a", ctx(LIST_SURFACES).with(Context::Results).with(Context::Filtered).with(Context::Contacts), alternate_bindings: &["mod+a", "X"]),
    // `h` is Focus's remind key, and `Left` is `collapse_thread`'s.
    cmd!(PrevView, "Previous view", "u", ctx(MESSAGE_SURFACES)),
    cmd!(Back, "Back", "Escape", ContextSet::ANY, requires: CHROME),
    // `alt+o`: the query holds the keyboard, so a bare `O` is a letter in it (#499).
    cmd!(
        ToggleResultOrder,
        "Toggle result order",
        "alt+o",
        ctx(&[Context::Search]).with(Context::Results)
    ),
    // `j` walks conversations; these walk the messages of the open one. `]`/`[` are the
    // defaults,
    // and `n`/`p` still work.
    cmd!(NextInConversation, "Next message in thread", "]", ctx(&[Context::List, Context::Conversation, Context::Reader]), alternate_bindings: &["n", "alt+Down"]),
    cmd!(PrevInConversation, "Previous message in thread", "[", ctx(&[Context::List, Context::Conversation, Context::Reader]), alternate_bindings: &["p", "alt+Up"]),
    // `z` is Gmail's undo, so folding takes `Z`; plain `space` cost the key every reading
    // surface turns pages with (#1402).
    cmd!(
        ToggleFold,
        "Fold or unfold this message",
        "Z",
        ctx(&[Context::Conversation])
    ),
    // `mod`, not a literal `ctrl`: it is Command on a Mac (#669), and `platform_bindings.rs`
    // requires
    // the tables to differ only in the primary modifier. Not a bare letter: a rare gesture on a
    // surface of constant verbs.
    cmd!(
        ViewOriginal,
        "View original",
        "mod+o",
        ctx(MESSAGE_SURFACES)
    ),
    // The composer's `Detach composer` has this key only where the composer is, so the two
    // never meet.
    // A terminal cannot tell `ctrl+shift+o` from `ctrl+o`, so it needs a key it can send.
    cmd!(ToggleReaderView, "Reader view", "mod+shift+o", ctx(MESSAGE_SURFACES), alternate_bindings: &["alt+o"]),
    // `alt+d`: `D` stops digesting a sender under the one keymap. The title reads "Show as
    // sent" while darkened.
    cmd!(DarkenMessage, "Darken this message", "alt+d", ctx(MESSAGE_SURFACES), requires: GRAPHICAL_MAIL),
    // The shifted open: shows the whole message as sent. Gmail binds no `O`.
    // Focus's open message is where the treatments are drawn; the three-pane readers draw
    // reader view and the terminal draws text.
    cmd!(SwitchTreatment, "Show original or app colours", "O", ctx(&[Context::Reader]), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(
        FindInMessage,
        "Find in message",
        "mod+f",
        ctx(MESSAGE_SURFACES).with(Context::Source)
    ),
    cmd!(FindNext, "Next match", "mod+g", ctx(MESSAGE_SURFACES), alternate_bindings: &["F3"]),
    // The composer's `mod+shift+g` never meets a message surface: compose takes the reading pane over.
    cmd!(FindPrevious, "Previous match", "mod+shift+g", ctx(MESSAGE_SURFACES), alternate_bindings: &["shift+F3"]),
    // `mod+equal` because `+` is shifted on most layouts.
    cmd!(ZoomIn, "Zoom in", "mod+plus", ctx(MESSAGE_SURFACES), alternate_bindings: &["mod+equal", "mod+KP_Add"], requires: GRAPHICAL_MAIL),
    cmd!(ZoomOut, "Zoom out", "mod+minus", ctx(MESSAGE_SURFACES), alternate_bindings: &["mod+KP_Subtract"], requires: GRAPHICAL_MAIL),
    cmd!(ZoomReset, "Actual size", "mod+0", ctx(MESSAGE_SURFACES), alternate_bindings: &["mod+KP_0"], requires: GRAPHICAL_MAIL),
    cmd!(ExpandAll, "Expand all", ";", ctx(&[Context::Conversation]), alternate_bindings: &["mod+shift+e"]),
    cmd!(Reply, "Reply", "r", ctx(REPLY_SURFACES).with(Context::Results), alternate_bindings: &["mod+r"]),
    cmd!(ReplyAll, "Reply to all", "a", ctx(REPLY_SURFACES), alternate_bindings: &["mod+shift+r"]),
    cmd!(Forward, "Forward", "f", ctx(REPLY_SURFACES), alternate_bindings: &["mod+shift+f"]),
    cmd!(Archive, "Archive", "e", ctx(MESSAGE_SURFACES).with(Context::Results).with(Context::Digest), alternate_bindings: &["mod+shift+a"], destructive: true, recovery: Recovery::Undo),
    // `d` is Focus's digest key under the one keymap.
    // Filtered too: nothing deletes automatically, but the person may delete what they see
    // there.
    cmd!(Delete, "Delete", "#", ctx(MESSAGE_SURFACES).with(Context::Results).with(Context::Filtered).with(Context::Calendar).with(Context::CalendarWindow), alternate_bindings: &["Delete"], destructive: true, recovery: Recovery::Undo),
    // A unified view has no single account to hold a destination; unavailable beats a no-op
    // (#182, ADR 0005 Q4).
    cmd!(Move, "Move to…", "v", ctx(MESSAGE_SURFACES).with(Context::Results), recovery: Recovery::Undo, requires: needs(&[Requirement::SingleAccount, Requirement::StoreOpen])),
    // A flag another client set must be clearable from every app.
    cmd!(Flag, "Flag", "s", ctx(MESSAGE_SURFACES).with(Context::Filtered), recovery: Recovery::Undo),
    // `ToggleRead` toggles, so both keys reach it: `I` reads an unread message, `U` unreads a
    // read one.
    cmd!(ToggleRead, "Mark read or unread", "I", ctx(MESSAGE_SURFACES).with(Context::Results).with(Context::Filtered), alternate_bindings: &["U"], recovery: Recovery::Undo),
    cmd!(Snooze, "Snooze", "b", ctx(MESSAGE_SURFACES).with(Context::Results), recovery: Recovery::Undo),
    cmd!(Unsnooze, "Unsnooze", "B", ctx(MESSAGE_SURFACES), recovery: Recovery::Undo),
    cmd!(RemindIfNoReply, "Remind if no reply…", "h", ctx(REPLY_SURFACES), alternate_bindings: &["mod+h"], recovery: Recovery::Undo, requires: FOCUS_MAIL),
    cmd!(AddLabel, "Add label…", "l", ctx(MESSAGE_SURFACES).with(Context::Results), recovery: Recovery::Undo),
    // Undone inside a short window, like a send, not from the undo stack (research R9).
    cmd!(AcceptInvite, "Accept invitation", "y", ctx(MESSAGE_SURFACES).with(Context::Calendar).with(Context::CalendarWindow), recovery: Recovery::Window, requires: FOCUS_MAIL),
    cmd!(DeclineInvite, "Decline invitation", "Y", ctx(MESSAGE_SURFACES).with(Context::Calendar).with(Context::CalendarWindow), recovery: Recovery::Window, requires: FOCUS_MAIL),
    cmd!(DigestRule, "Digest rule…", "d", ctx(MESSAGE_SURFACES).with(Context::Digest), requires: FOCUS_MAIL),
    cmd!(StopDigestingSender, "Stop digesting this sender", "D", ctx(&[Context::Digest, Context::Reader]), recovery: Recovery::Undo, requires: FOCUS_MAIL),
    cmd!(ViewSource, "Source and verification", "V", ctx(MESSAGE_SURFACES), requires: FOCUS_MAIL),
    cmd!(Print, "Print…", "mod+p", ctx(MESSAGE_SURFACES), requires: FOCUS_MAIL),
    cmd!(TranslateMessage, "Translate", "t", Context::Reader.as_set(), requires: TRANSLATOR_MAIL),
    cmd!(SummariseThread, "Summarise thread", "S", ctx(MESSAGE_SURFACES), requires: needs(&[Requirement::StoreOpen, Requirement::Focus, Requirement::ThreadSummary])),
    cmd!(CatchMeUp, "Catch me up", "g h", ctx(LIST_SURFACES), requires: needs(&[Requirement::StoreOpen, Requirement::Focus, Requirement::CatchUp])),
    cmd!(ShowModelInput, "Show what was sent", "g m", ctx(MESSAGE_SURFACES), requires: needs(&[Requirement::StoreOpen, Requirement::Focus, Requirement::ThreadSummary])),
    cmd!(OpenAttachmentOrLink, "Open attachment or link…", "A", ctx(MESSAGE_SURFACES), requires: FOCUS_MAIL),
    cmd!(DismissMarker, "Dismiss marker", "-", ctx(MESSAGE_SURFACES), recovery: Recovery::Undo, requires: FOCUS_MAIL),
    cmd!(DismissOrder, "Dismiss order", "=", ctx(MESSAGE_SURFACES), recovery: Recovery::Undo, requires: FOCUS_MAIL),
    cmd!(DismissBill, "Dismiss bill", "plus", ctx(MESSAGE_SURFACES), recovery: Recovery::Undo, requires: FOCUS_MAIL),
    cmd!(DismissWarning, "Dismiss warning", "_", Context::Reader.as_set(), requires: FOCUS_MAIL),
    cmd!(MoreActions, "More actions", ".", Context::Reader.as_set(), requires: FOCUS_MAIL),
    cmd!(ToggleReadingPane, "Read beside the list or over it", "F8", ctx(&[Context::List]), requires: FOCUS_MAIL),
    cmd!(Search, "Search", "/", ctx(GO_SURFACES).with(Context::Results).with(Context::Outline), alternate_bindings: &["alt+mod+f"]),
    // Shares `mod+s` with `save_draft`: the contexts do not overlap.
    cmd!(
        SaveSearch,
        "Save search as folder",
        "mod+s",
        Context::Search.as_set().with(Context::Results)
    ),
    // A terminal delivers `ctrl+BackSpace` as plain backspace.
    // In the results, where nothing matched, the same key clears the filters rather than add a
    // second meaning.
    cmd!(BackToWords, "Back to words", "mod+BackSpace", Context::Search.as_set().with(Context::Results), alternate_bindings: &["alt+BackSpace"], requires: FOCUS_MAIL),
    // Where `mod+Return` sends in the composer: contexts do not overlap.
    cmd!(ShowAllResults, "Show all results", "mod+Return", Context::Search.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    // Linux uses Alt+Delete because `alt+BackSpace` is the terminal's back to words
    // (`binding_offered_on`).
    cmd!(ForgetRecent, "Forget recent search", "alt+BackSpace", Context::Search.as_set(), alternate_bindings: &["alt+Delete"], requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ExcludeSuggestion, "Exclude suggestion", "alt+Return", Context::Search.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(HistoryBack, "Back in history", "mod+bracketleft", ctx(&[Context::List, Context::Results]), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(HistoryForward, "Forward in history", "mod+bracketright", ctx(&[Context::List, Context::Results]), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ResultsConversations, "Show threads", "mod+alt+1", Context::Results.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ResultsFiles, "Show files", "mod+alt+2", Context::Results.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ResultsPeople, "Show people", "mod+alt+3", Context::Results.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ResultsEvents, "Show events", "mod+alt+4", Context::Results.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(FilterFrom, "Filter by sender", "alt+f", Context::Results.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(FilterTo, "Filter by recipient", "alt+t", Context::Results.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(FilterDate, "Filter by date", "alt+d", Context::Results.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(FilterAnywhere, "Filter by folder", "alt+w", Context::Results.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(FilterLabel, "Filter by label", "alt+l", Context::Results.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(StepRangeBack, "Earlier month", "alt+Left", Context::Results.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(StepRangeForward, "Later month", "alt+Right", Context::Results.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(QuickLook, "Quick Look", "space", Context::Results.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(NextMatch, "Next match", "]", Context::Results.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(PrevMatch, "Previous match", "[", Context::Results.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(PickRelaxation1, "Run looser search 1", "1", Context::Results.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(PickRelaxation2, "Run looser search 2", "2", Context::Results.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(PickRelaxation3, "Run looser search 3", "3", Context::Results.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(PickRelaxation4, "Run looser search 4", "4", Context::Results.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(SaveFile, "Save file", "mod+Down", Context::Results.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(Compose, "Compose", "c", ctx(MESSAGE_SURFACES), alternate_bindings: &["mod+n"]),
    // `alt+s` first: a terminal delivers it everywhere, where many take `ctrl+Return` or
    // `alt+Return` for fullscreen.
    // Not destructive — but it is externally visible and irreversible once
    // the queue drains, so it earns an undo-send window rather than a modal.
    cmd!(Send, "Send", "mod+Return", Context::Composer.as_set(), alternate_bindings: &["alt+s", "alt+Return"], recovery: Recovery::Window),
    // Its own keystroke, not a modifier on Send's: it opens a picker rather than sending.
    cmd!(ScheduleSend, "Schedule send…", "mod+shift+Return", Context::Composer.as_set(), alternate_bindings: &["alt+S"]),
    cmd!(SaveDraft, "Save draft", "mod+s", Context::Composer.as_set()),
    // Typed prose has no other copy anywhere, so this one asks first.
    cmd!(DiscardDraft, "Discard draft", "mod+d", Context::Composer.as_set(), destructive: true, recovery: Recovery::Confirm),
    // Not palette-only: every command is reachable by keyboard (`command_registry.rs`). Not
    // `mod+shift+s`, which an extension binds in List (#495).
    // No `Undo`: this settles a claim about the world, so the correction is to send again
    // (#674;
    // see `Actions::mark_sent`).
    cmd!(MarkSent, "Mark as sent", "mod+shift+m", ctx(&[Context::List, Context::Composer]), alternate_bindings: &["alt+m"]),
    // Moved off `mod+shift+r`: macOS gives Reply to all that chord, and Thunderbird's Reply All
    // resolves there on Freedesktop. Retry is Postio's own verb, so it yields.
    // List for the Outbox and Drafts; Composer because the same draft can be open there with
    // its failure showing (#1487).
    cmd!(RetrySend, "Retry send", "mod+shift+y", ctx(&[Context::List, Context::Composer]), alternate_bindings: &["alt+r"]),
    // Refused once the submission is in flight (ADR 0021); asking again is `RetrySend`.
    cmd!(CancelSend, "Cancel send", "mod+shift+x", ctx(&[Context::List, Context::Composer]), alternate_bindings: &["alt+x"]),
    cmd!(AttachFile, "Attach file…", "mod+shift+a", Context::Composer.as_set(), alternate_bindings: &["alt+a"]),
    cmd!(CopyFields, "Cc and Bcc", "mod+shift+c", Context::Composer.as_set(), alternate_bindings: &["alt+c"]),
    cmd!(InsertImage, "Insert image…", "mod+shift+g", Context::Composer.as_set(), alternate_bindings: &["alt+g"]),
    // `alt+e` went to `reply_to_latest`; a legacy terminal cannot deliver `ctrl+shift+e`
    // (`terminal::legacy_deliverable`), hence `alt+shift+e`.
    cmd!(EditExternally, "Edit in external editor", "mod+shift+e", Context::Composer.as_set(), alternate_bindings: &["alt+shift+e"], requires: TERMINAL_MAIL),
    cmd!(TogglePreview, "Toggle preview", "mod+shift+p", Context::Composer.as_set(), alternate_bindings: &["alt+p"], requires: TERMINAL_MAIL),
    // ctrl+b is the sidebar everywhere mail is read; the composer is not
    // a message surface, so the convention every editor shares wins here.
    cmd!(Bold, "Bold", "mod+b", Context::Composer.as_set()),
    cmd!(Italic, "Italic", "mod+i", Context::Composer.as_set(), alternate_bindings: &["alt+i"]),
    // The editors' `mod+alt+<level>` shelf; not `mod+shift+<n>`, which on a Mac is a screenshot.
    // A terminal cannot send `ctrl+alt+1` (`terminal::legacy_deliverable`), so it gets `alt+1`.
    cmd!(Heading1, "Heading 1", "mod+alt+1", Context::Composer.as_set(), alternate_bindings: &["alt+1"]),
    cmd!(Heading2, "Heading 2", "mod+alt+2", Context::Composer.as_set(), alternate_bindings: &["alt+2"]),
    cmd!(Heading3, "Heading 3", "mod+alt+3", Context::Composer.as_set(), alternate_bindings: &["alt+3"]),
    cmd!(Heading4, "Heading 4", "mod+alt+4", Context::Composer.as_set(), alternate_bindings: &["alt+4"]),
    cmd!(Heading5, "Heading 5", "mod+alt+5", Context::Composer.as_set(), alternate_bindings: &["alt+5"]),
    cmd!(Heading6, "Heading 6", "mod+alt+6", Context::Composer.as_set(), alternate_bindings: &["alt+6"]),
    // Docs' paragraph style key, on the heading shelf (spec 014 R7).
    cmd!(NormalText, "Normal text", "mod+alt+0", Context::Composer.as_set(), alternate_bindings: &["alt+0"]),
    cmd!(BulletList, "Bulleted list", "mod+shift+8", Context::Composer.as_set(), alternate_bindings: &["alt+8"]),
    cmd!(NumberedList, "Numbered list", "mod+shift+7", Context::Composer.as_set(), alternate_bindings: &["alt+7"]),
    // Everywhere else this is ctrl+k, and here ctrl+k is the palette —
    // which is universal or it is not a palette. Shift is the tax.
    cmd!(InsertLink, "Insert link…", "mod+shift+k", Context::Composer.as_set(), alternate_bindings: &["alt+k"]),
    cmd!(SuggestSubject, "Suggest a subject", "mod+shift+j", Context::Composer.as_set(), alternate_bindings: &["alt+j"]),
    cmd!(QuoteBlock, "Quote block", "mod+shift+9", Context::Composer.as_set(), alternate_bindings: &["alt+9"]),
    // Docs' alt+shift+5 is heading 5's terminal key, and Slack's mod+shift+x is Cancel send here (spec 014 R7).
    cmd!(Strikethrough, "Strikethrough", "mod+shift+s", Context::Composer.as_set(), alternate_bindings: &["alt+asciitilde"]),
    // GitHub's.
    cmd!(InlineCode, "Inline code", "mod+e", Context::Composer.as_set(), alternate_bindings: &["alt+grave"]),
    cmd!(CodeBlock, "Code block", "mod+alt+c", Context::Composer.as_set(), alternate_bindings: &["alt+C"]),
    cmd!(CodeLanguage, "Code language", "mod+alt+C", Context::Composer.as_set(), requires: GRAPHICAL_MAIL),
    // Beside the lists' and the quote's mod+shift+7 to 9.
    cmd!(TaskList, "Task list", "mod+shift+6", Context::Composer.as_set(), alternate_bindings: &["alt+t"]),
    cmd!(ToggleTask, "Done or not done", "mod+alt+x", Context::Composer.as_set(), alternate_bindings: &["alt+X"]),
    // Docs' indent keys.
    cmd!(Indent, "Indent", "mod+bracketright", Context::Composer.as_set(), alternate_bindings: &["alt+greater"]),
    cmd!(Outdent, "Outdent", "mod+bracketleft", Context::Composer.as_set(), alternate_bindings: &["alt+less"]),
    cmd!(Divider, "Divider", "mod+alt+minus", Context::Composer.as_set(), alternate_bindings: &["alt+minus"]),
    cmd!(LineBreak, "Line break", "shift+Return", Context::Composer.as_set(), requires: GRAPHICAL_MAIL),
    // Not mod+alt+t, which is GNOME's terminal.
    cmd!(Table, "Table", "mod+shift+t", Context::Composer.as_set(), alternate_bindings: &["alt+bar"]),
    // Docs' clear formatting.
    cmd!(ClearFormatting, "Clear formatting", "mod+backslash", Context::Composer.as_set(), alternate_bindings: &["alt+backslash"]),
    cmd!(TableRowBelow, "Add row below", "1", Context::TablePicker.as_set(), requires: GRAPHICAL_MAIL),
    cmd!(TableRowAbove, "Add row above", "2", Context::TablePicker.as_set(), requires: GRAPHICAL_MAIL),
    cmd!(TableColumnRight, "Add column right", "3", Context::TablePicker.as_set(), requires: GRAPHICAL_MAIL),
    cmd!(TableColumnLeft, "Add column left", "4", Context::TablePicker.as_set(), requires: GRAPHICAL_MAIL),
    cmd!(TableDeleteRow, "Delete row", "5", Context::TablePicker.as_set(), requires: GRAPHICAL_MAIL),
    cmd!(TableDeleteColumn, "Delete column", "6", Context::TablePicker.as_set(), requires: GRAPHICAL_MAIL),
    cmd!(TableAlignLeft, "Align column left", "l", Context::TablePicker.as_set(), requires: GRAPHICAL_MAIL),
    cmd!(TableAlignCenter, "Align column center", "c", Context::TablePicker.as_set(), requires: GRAPHICAL_MAIL),
    cmd!(TableAlignRight, "Align column right", "r", Context::TablePicker.as_set(), requires: GRAPHICAL_MAIL),
    cmd!(TableDelete, "Delete table", "Delete", Context::TablePicker.as_set(), requires: GRAPHICAL_MAIL),
    cmd!(PasteMarkdown, "Paste as Markdown", "mod+alt+v", Context::Composer.as_set(), alternate_bindings: &["alt+V"], requires: GRAPHICAL_MAIL),
    cmd!(Formatting, "Formatting", "mod+alt+f", Context::Composer.as_set(), alternate_bindings: &["alt+F"], requires: GRAPHICAL_MAIL),
    // The terminal's body is Markdown already, so it has nothing to switch to.
    cmd!(ToggleMarkdownSource, "Edit as Markdown or rich text", "mod+alt+s", Context::Composer.as_set(), requires: GRAPHICAL_MAIL),
    // Fetches only on this press (spec 014 FR-031).
    cmd!(AttachRemoteImage, "Download and attach image", "mod+alt+i", Context::Composer.as_set(), alternate_bindings: &["alt+I"]),
    // -- View and application --------------------------------------------
    // `mod+z` too; a terminal delivers it as `ctrl+z` and nothing there suspends.
    // Also the account list: removal is a soft delete with a toast wired to
    // `AccountRepository::restore`,
    // so undo reaches it while the toast is up (#464, ADR 0005 Q6c). Digest, Filtered and
    // Contacts
    // edits are undoable on the global stack, so `z` must work there.
    cmd!(Undo, "Undo", "z", ctx(MESSAGE_SURFACES).with(Context::Accounts).with(Context::Digest).with(Context::Filtered).with(Context::Contacts).with(Context::ContactPopover).with(Context::Results).with(Context::Calendar).with(Context::CalendarWindow), alternate_bindings: &["mod+z"]),
    cmd!(CommandPalette, "Command palette", "mod+k", ContextSet::ANY, requires: CHROME),
    // Not while composing or searching: there `?` is a character.
    cmd!(CheatSheet, "Keyboard shortcuts", "?", ctx(SHEET_SURFACES), requires: CHROME),
    cmd!(Settings, "Settings", "mod+comma", ContextSet::ANY, alternate_bindings: &["alt+comma"]),
    // Not a letter: a rare act, and every unmodified message-surface key is a verb used dozens
    // of times a session.
    // Without Contacts, where `mod+shift+n` is New contact.
    cmd!(AddAccount, "Add account", "mod+shift+n", ContextSet::ANY.without(Context::Contacts), alternate_bindings: &["alt+n"]),
    cmd!(EditConfig, "Edit configuration", "mod+e", ctx(MESSAGE_SURFACES), requires: CHROME),
    cmd!(Quit, "Quit Postio", "mod+q", ContextSet::ANY, requires: CHROME),
    // The bare `i` is the contact popover's, so images take the modified pair.
    cmd!(
        ShowImages,
        "Show remote images",
        "alt+i",
        ctx(MESSAGE_SURFACES)
    ),
    cmd!(
        AlwaysShowImages,
        "Always show images from this sender",
        "alt+I",
        ctx(MESSAGE_SURFACES)
    ),
    // Shifted and deliberate: an unsubscribe tells the sender the address is read.
    cmd!(
        Unsubscribe,
        "Unsubscribe from this list",
        "M",
        ctx(MESSAGE_SURFACES)
            .with(Context::Digest)
            .with(Context::Contacts)
    ),
    // `C` for clear: a shifted letter spells a deliberate act, pressed only after `M` and a
    // look at the count (#1953).
    cmd!(ClearListMail, "Clear what the list sent", "C", ctx(MESSAGE_SURFACES).with(Context::Digest), recovery: Recovery::Undo),
    cmd!(GoToFolders, "Go to folders", "g l", ctx(LIST_SURFACES)),
    // Targets the role, not a name, so an inbox a provider names otherwise is still where `g i`
    // goes.
    cmd!(
        GoToInbox,
        "Go to inbox",
        "g i",
        ctx(GO_SURFACES)
            .with(Context::Filtered)
            .with(Context::Digest)
    ),
    cmd!(GoToDrafts, "Go to drafts", "g d", ctx(GO_SURFACES)),
    cmd!(GoToSent, "Go to sent", "g t", ctx(GO_SURFACES)),
    cmd!(GoToFlagged, "Go to flagged", "g s", ctx(GO_SURFACES)),
    cmd!(GoToArchive, "Go to archive", "g a", ctx(GO_SURFACES)),
    cmd!(GoToSnoozed, "Go to snoozed", "g b", ctx(GO_SURFACES)),
    cmd!(GoToOutbox, "Go to outbox", "g o", ctx(GO_SURFACES), requires: FOCUS_MAIL),
    cmd!(GoToJunk, "Go to junk", "g j", ctx(GO_SURFACES), requires: FOCUS_MAIL),
    cmd!(GoToTrash, "Go to trash", "g #", ctx(GO_SURFACES), requires: FOCUS_MAIL),
    cmd!(GoToFiltered, "Go to Filtered", "g f", ctx(GO_SURFACES), requires: FOCUS_MAIL),
    cmd!(GoToDigestRules, "Go to digest rules", "g r", ctx(GO_SURFACES), requires: FOCUS_MAIL),
    cmd!(SavedSearch1, "Saved search 1", "alt+1", ctx(GO_SURFACES)),
    cmd!(SavedSearch2, "Saved search 2", "alt+2", ctx(GO_SURFACES)),
    cmd!(SavedSearch3, "Saved search 3", "alt+3", ctx(GO_SURFACES)),
    cmd!(SavedSearch4, "Saved search 4", "alt+4", ctx(GO_SURFACES)),
    cmd!(ToggleHasAction, "Show only what has an action", "!", ctx(&[Context::List]).with(Context::Results), requires: FOCUS_MAIL),
    cmd!(
        ToggleAccountEnabled,
        "Enable or disable account",
        "Return",
        ctx(&[Context::Accounts])
    ),
    // Removal is a soft delete with a toast wired to `AccountRepository::restore`, so there is
    // something to undo while the toast is up (#464).
    cmd!(RemoveAccount, "Remove account", "Delete", ctx(&[Context::Accounts]), destructive: true, recovery: Recovery::Undo),
    cmd!(
        UpdateCredential,
        "Update account credential",
        "c",
        ctx(&[Context::Accounts])
    ),
    cmd!(
        RebuildAccountIndex,
        "Rebuild search index",
        "r",
        ctx(&[Context::Accounts])
    ),
    // "Default", never "primary" or "main": those suggest this account is more the user's
    // (#960).
    cmd!(
        SetDefaultAccount,
        "Set as default account",
        "m",
        ctx(&[Context::Accounts])
    ),
    cmd!(MapMailboxRole, "Map mailbox role", "M", ctx(&[Context::Accounts]), recovery: Recovery::Undo),
    cmd!(RenameFolder, "Rename folder", "F2", ctx(&[Context::List, Context::Sidebar, Context::Picker]), recovery: Recovery::Undo),
    cmd!(CreateFolder, "New folder", "F7", ctx(&[Context::List, Context::Sidebar]), recovery: Recovery::Undo),
    cmd!(DeleteFolder, "Delete folder", "shift+F7", ctx(&[Context::List, Context::Sidebar, Context::Picker]), recovery: Recovery::Undo),
    // Deliberately not `SingleAccount`: this is the command that *leaves*
    // a single-account scope, so requiring one would switch itself off.
    cmd!(
        NextScope,
        "Next scope",
        "g n",
        ctx(&[Context::Sidebar, Context::List])
    ),
    // Also the retry for empty and error states: "retry now" and "check now" are one command.
    cmd!(Refresh, "Refresh", "F5", ctx(MESSAGE_SURFACES)),
    // -- Reader --------------------------------------------------------
    // The conversation is here too so `Page_Up` and `Page_Down` serve the same surfaces
    // (#1402).
    cmd!(ScrollReaderDown, "Scroll reading pane down", "Page_Down", ctx(&[Context::List, Context::Reader, Context::Conversation]), alternate_bindings: &["space"]),
    cmd!(ScrollReaderUp, "Scroll reading pane up", "Page_Up", ctx(MESSAGE_SURFACES), alternate_bindings: &["shift+space"]),
    cmd!(PickerChoose0, "Choose option 0", "0", Context::Picker.as_set(), requires: FOCUS_MAIL),
    cmd!(PickerChoose1, "Choose option 1", "1", Context::Picker.as_set(), requires: FOCUS_MAIL),
    cmd!(PickerChoose2, "Choose option 2", "2", Context::Picker.as_set(), requires: FOCUS_MAIL),
    cmd!(PickerChoose3, "Choose option 3", "3", Context::Picker.as_set(), requires: FOCUS_MAIL),
    cmd!(PickerChoose4, "Choose option 4", "4", Context::Picker.as_set(), requires: FOCUS_MAIL),
    cmd!(PickerChoose5, "Choose option 5", "5", Context::Picker.as_set(), requires: FOCUS_MAIL),
    cmd!(PickerChoose6, "Choose option 6", "6", Context::Picker.as_set(), requires: FOCUS_MAIL),
    cmd!(PickerChoose7, "Choose option 7", "7", Context::Picker.as_set(), requires: FOCUS_MAIL),
    cmd!(PickerChoose8, "Choose option 8", "8", Context::Picker.as_set(), requires: FOCUS_MAIL),
    cmd!(PickerChoose9, "Choose option 9", "9", Context::Picker.as_set(), requires: FOCUS_MAIL),
    cmd!(PickerTypeDate, "Type a date", "tab", Context::Picker.as_set(), requires: FOCUS_MAIL),
    cmd!(PickerToggle, "Toggle option", "space", Context::Picker.as_set(), requires: FOCUS_MAIL),
    cmd!(PickerConfirm, "Confirm", "Return", Context::Picker.as_set(), requires: FOCUS_MAIL),
    cmd!(NextReference, "Next reference", "]", Context::Digest.as_set(), requires: FOCUS_MAIL),
    cmd!(PrevReference, "Previous reference", "[", Context::Digest.as_set(), requires: FOCUS_MAIL),
    cmd!(ToggleDigestSummary, "Summary or messages", "tab", Context::Digest.as_set(), requires: FOCUS_MAIL),
    cmd!(RestoreFiltered, "Restore to inbox", "R", Context::Filtered.as_set(), recovery: Recovery::Undo, requires: FOCUS_MAIL),
    cmd!(FilteredTab1, "Reason 1", "1", Context::Filtered.as_set(), requires: FOCUS_MAIL),
    cmd!(FilteredTab2, "Reason 2", "2", Context::Filtered.as_set(), requires: FOCUS_MAIL),
    cmd!(FilteredTab3, "Reason 3", "3", Context::Filtered.as_set(), requires: FOCUS_MAIL),
    cmd!(FilteredTab4, "Reason 4", "4", Context::Filtered.as_set(), requires: FOCUS_MAIL),
    cmd!(FilteredTab5, "Reason 5", "5", Context::Filtered.as_set(), requires: FOCUS_MAIL),
    cmd!(FilteredTab6, "Reason 6", "6", Context::Filtered.as_set(), requires: FOCUS_MAIL),
    cmd!(FilteredTab7, "Reason 7", "7", Context::Filtered.as_set(), requires: FOCUS_MAIL),
    cmd!(SourceTabVerification, "Verification", "1", Context::Source.as_set(), requires: FOCUS_MAIL),
    cmd!(SourceTabHeaders, "Headers", "2", Context::Source.as_set(), requires: FOCUS_MAIL),
    cmd!(SourceTabRaw, "Raw", "3", Context::Source.as_set(), requires: FOCUS_MAIL),
    cmd!(CopySource, "Copy all", "mod+c", Context::Source.as_set(), requires: FOCUS_MAIL),
    cmd!(SaveSource, "Save as .eml…", "mod+s", Context::Source.as_set(), requires: FOCUS_MAIL),
    cmd!(UnfoldPart, "Show", "Return", Context::Source.as_set(), requires: FOCUS_MAIL),
    cmd!(AcceptKey, "Accept this key", "a", Context::Source.as_set(), recovery: Recovery::Undo, requires: FOCUS_MAIL),
    cmd!(ForgetKey, "Forget this key", "x", Context::Source.as_set(), recovery: Recovery::Undo, requires: FOCUS_MAIL),
    cmd!(ImportKey, "Import key…", "i", Context::Source.as_set(), requires: FOCUS_MAIL),
    cmd!(SweepInbox, "Filter what is in the inbox…", "F", Context::List.as_set(), destructive: true, recovery: Recovery::Undo, requires: FOCUS_MAIL),
    cmd!(CaptureTask, "Capture a task…", "T", ctx(CAPTURE_SURFACES), requires: FOCUS_MAIL),
    cmd!(CaptureNote, "Capture a note…", "N", ctx(CAPTURE_SURFACES), requires: FOCUS_MAIL),
    cmd!(CaptureChangeProject, "Change project", "mod+p", Context::Capture.as_set(), requires: FOCUS_MAIL),
    cmd!(CaptureUseSubject, "Use the subject instead", "alt+s", Context::Capture.as_set(), requires: FOCUS_MAIL),
    // It appends a line to a note on this computer, which the person
    // can delete there; Postio never edits a note beyond appending.
    cmd!(CaptureWrite, "Add to the vault", "mod+Return", Context::Capture.as_set(), alternate_bindings: &["alt+Return"], requires: FOCUS_MAIL),
    // Whether the dialog offers it at all depends on `[focus.model]`, which the registry does
    // not
    // read (`ModelFeature::LikeThis`).
    cmd!(DigestLikeThis, "Digest mail like this", "L", Context::List.as_set(), requires: FOCUS_MAIL),
    cmd!(EventFromMessage, "Event from this message", "E", Context::Reader.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ContactFromSignature, "Contact from this signature", "P", Context::Reader.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(AcceptOffer, "Add what the notice offers", "mod+alt+a", Context::Reader.as_set(), recovery: Recovery::Undo, requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(SuggestReply, "Suggest a reply", "mod+j", Context::Composer.as_set(), alternate_bindings: &["alt+J"], requires: FOCUS_MAIL),
    cmd!(RewriteShorter, "Rewrite shorter", "mod+alt+w", Context::Composer.as_set(), requires: FOCUS_MAIL),
    cmd!(RewriteFriendlier, "Rewrite friendlier", "mod+alt+k", Context::Composer.as_set(), requires: FOCUS_MAIL),
    cmd!(RewriteFormal, "Rewrite more formal", "mod+alt+p", Context::Composer.as_set(), requires: FOCUS_MAIL),
    cmd!(FixGrammar, "Fix spelling and grammar", "mod+alt+g", Context::Composer.as_set(), requires: FOCUS_MAIL),
    cmd!(TranslateReply, "Translate my reply", "mod+shift+l", Context::Composer.as_set(), requires: TRANSLATOR_COMPOSER),
    cmd!(UseSuggestion, "Use the suggestion", "mod+alt+j", Context::Composer.as_set(), alternate_bindings: &["alt+u"], requires: FOCUS_MAIL),
    cmd!(DismissSuggestion, "Dismiss the suggestion", "mod+alt+d", Context::Composer.as_set(), requires: FOCUS_MAIL),
    // Focus's, drawn: the terminal has no Contacts surface.
    cmd!(OpenContacts, "Contacts", "g c", ctx(GO_SURFACES), requires: FOCUS_GRAPHICAL_MAIL),
    // Not the search bar: `i` there is a letter being typed.
    cmd!(ContactPopover, "Contact popover", "i", ctx(MESSAGE_SURFACES).with(Context::Results).with(Context::Contacts), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ContactOpenCard, "Open card", "mod+i", Context::ContactPopover.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ContactAdd, "Add contact", "mod+Return", Context::ContactPopover.as_set(), recovery: Recovery::Undo, requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ContactIgnore, "Ignore sender", "mod+BackSpace", Context::ContactPopover.as_set(), recovery: Recovery::Undo, requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ContactArrivalPrev, "Arrival: previous", "Left", Context::ContactPopover.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ContactArrivalNext, "Arrival: next", "Right", Context::ContactPopover.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ContactSetArrival, "Choose where this sender's mail arrives", "0", Context::ContactPopover.as_set(), recovery: Recovery::Undo, requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ContactShowMail, "Show mail", "Return", ctx(CONTACTS).with(Context::ContactPopover), alternate_bindings: &["o"], requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ContactCompose, "Write to", "c", ctx(CONTACTS).with(Context::ContactPopover), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ContactsFilter, "Filter contacts", "/", ctx(CONTACTS), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ContactsTabPrevious, "Previous kind tab", "[", ctx(CONTACTS), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ContactsTabNext, "Next kind tab", "]", ctx(CONTACTS), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ContactsToggleEveryone, "Everyone from mail", "v e", ctx(CONTACTS), requires: FOCUS_GRAPHICAL_MAIL),
    // `J` extends the selection being merged and `x` marks it; the id keeps 005's word, "join",
    // while the screen says Merge.
    cmd!(ContactJoin, "Merge", "m", ctx(CONTACTS), recovery: Recovery::Undo, requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ContactAddAddress, "Add address", "plus", ctx(CONTACTS), recovery: Recovery::Undo, requires: FOCUS_GRAPHICAL_MAIL),
    // Bare `-` rather than `minus`: the Mac draws both as one accelerator and its menu test
    // rejects two spellings.
    cmd!(ContactDetachAddress, "Detach address", "-", ctx(CONTACTS), recovery: Recovery::Undo, requires: FOCUS_GRAPHICAL_MAIL),
    // Not `*`, the first key of Select all's `* a`, which would wait for a second key.
    cmd!(ContactSetPreferred, "Use this address first", "P", ctx(CONTACTS), recovery: Recovery::Undo, requires: FOCUS_GRAPHICAL_MAIL),
    // Contacts is excluded from `add_account`, which holds `mod+shift+n` in every other
    // context.
    cmd!(ContactNew, "New contact", "mod+shift+n", ctx(CONTACTS), recovery: Recovery::Undo, requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ContactEdit, "Edit contact", "mod+e", ctx(CONTACTS), recovery: Recovery::Undo, requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ContactSave, "Save contact", "mod+s", ctx(CONTACTS), recovery: Recovery::Undo, requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ContactDelete, "Delete", "d", ctx(CONTACTS), alternate_bindings: &["Delete"], destructive: true, recovery: Recovery::Undo, requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ContactRestore, "Restore contact", "r", ctx(CONTACTS), recovery: Recovery::Undo, requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ContactsToggleDeleted, "Deleted contacts", "v d", ctx(CONTACTS), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ContactsSuggestions, "Review contacts", "g w", ctx(GO_SURFACES).with(Context::Contacts), requires: FOCUS_GRAPHICAL_MAIL),
    // Not `X`, which is also Select all's alternate.
    cmd!(SuggestionDismiss, "Not the same person", "n", ctx(CONTACTS), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ContactGroupNew, "New group", "g n", ctx(CONTACTS), recovery: Recovery::Undo, requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ContactGroupRename, "Rename group", "R", ctx(CONTACTS), recovery: Recovery::Undo, requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ContactGroupAdd, "Add to group", "l", ctx(CONTACTS), recovery: Recovery::Undo, requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ContactGroupRemove, "Remove from group", "L", ctx(CONTACTS), recovery: Recovery::Undo, requires: FOCUS_GRAPHICAL_MAIL),
    // Import only adds, and its summary says what it merged; there is no unit to take back.
    cmd!(ContactsImport, "Import contacts", "v i", ctx(CONTACTS), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ContactsExport, "Export contacts", "v x", ctx(CONTACTS), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ContactsSync, "Sync contacts", "v y", ctx(CONTACTS), requires: FOCUS_GRAPHICAL_MAIL),
    // Drawn as pixels: the terminal app keeps its own thread view, so it offers none and keeps the
    // keys free.
    cmd!(ExpandThread, "Expand thread", "Right", ctx(&[Context::List, Context::Results]).with(Context::Filtered), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(CollapseThread, "Collapse thread", "Left", ctx(&[Context::List, Context::Results]).with(Context::Filtered), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(FirstInConversation, "First message in thread", "{", Context::Reader.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(LatestInConversation, "Latest message in thread", "}", Context::Reader.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(FirstUnreadInConversation, "First unread message in thread", "g u", ctx(&[Context::Reader, Context::Outline]), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(OutlineFirstUnread, "First unread message", "u", Context::Outline.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ThreadOutline, "Thread outline", "alt+t", ctx(&[Context::Reader, Context::List]), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ThreadMenu, "Thread menu", "alt+period", Context::Reader.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    // Not the terminal: there `alt+e` is the composer's external editor.
    cmd!(ReplyToLatest, "Reply to latest message", "alt+e", ctx(&[Context::List, Context::Reader, Context::Results, Context::Composer]), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(MuteThread, "Mute thread", "m", ctx(&[Context::List, Context::Reader, Context::Results]), recovery: Recovery::Undo, requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(SplitThread, "Split into its own thread", "alt+shift+s", Context::Reader.as_set(), recovery: Recovery::Undo, requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(MoveThisMessage, "Move this message", "alt+v", ctx(&[Context::Reader, Context::List, Context::Results]), recovery: Recovery::Undo, requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(DeleteThisMessage, "Delete this message", "alt+BackSpace", ctx(&[Context::Reader, Context::List, Context::Results]), alternate_bindings: &["alt+Delete"], destructive: true, recovery: Recovery::Undo, requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ForwardWhat1, "Forward this message", "1", Context::ForwardChooser.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ForwardWhat2, "Forward the whole thread", "2", Context::ForwardChooser.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ForwardWhat3, "Forward the attachments", "3", Context::ForwardChooser.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    // Not the terminal: the reply footer is drawn as pixels.
    cmd!(ShowNewer, "Show newer messages", "mod+shift+Down", Context::Composer.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ExpandQuoted, "Expand quoted text", "mod+shift+q", Context::Composer.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(GoToCalendar, "Calendar", "g e", ctx(SECTIONED), alternate_bindings: &["mod+2"], requires: FOCUS_MAIL),
    cmd!(CalendarPrevious, "Earlier", "[", ctx(CALENDAR), requires: FOCUS_MAIL),
    cmd!(CalendarNext, "Later", "]", ctx(CALENDAR), requires: FOCUS_MAIL),
    cmd!(CalendarToday, "Today", ".", ctx(CALENDAR), requires: FOCUS_MAIL),
    cmd!(GoToMail, "Mail", "mod+1", ctx(SECTIONED), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(GoToToday, "Today", "g y", ctx(SECTIONED), alternate_bindings: &["mod+3"], requires: FOCUS_MAIL),
    cmd!(CalendarDay, "Day", "1", ctx(CALENDAR), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(CalendarPlan, "Plan", "2", ctx(CALENDAR), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(CalendarWeek, "Week", "3", ctx(CALENDAR), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(CalendarMonth, "Month", "4", ctx(CALENDAR), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(CalendarPreviousDay, "Previous day", "h", ctx(CALENDAR), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(CalendarNextDay, "Next day", "l", ctx(CALENDAR), requires: FOCUS_GRAPHICAL_MAIL),
    // Not next to `ctrl+d`. Discard is the one composer verb that cannot
    // be undone, and a fat-fingered neighbour of it is a draft gone.
    cmd!(PopOut, "Open in its own window", "mod+shift+o", ctx(&[Context::Calendar, Context::Composer]), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(PopIn, "Back into the main window", "mod+shift+o", ctx(&[Context::CalendarWindow, Context::ComposerWindow]), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(CloseWindow, "Close window", "mod+w", ContextSet::ANY, requires: needs(&[Requirement::Graphical])),
    cmd!(NewEvent, "New event", "c", ctx(CALENDAR), alternate_bindings: &["mod+n"], recovery: Recovery::Undo, requires: FOCUS_MAIL),
    cmd!(EditEvent, "Edit event", "mod+e", ctx(CALENDAR), recovery: Recovery::Undo, requires: FOCUS_MAIL),
    cmd!(MoveEvent, "Move to…", "v", ctx(CALENDAR), recovery: Recovery::Undo, requires: FOCUS_MAIL),
    // Not `mod+d`, which discards a draft in the composer.
    cmd!(DuplicateEvent, "Duplicate", "mod+shift+d", ctx(CALENDAR), alternate_bindings: &["alt+D"], recovery: Recovery::Undo, requires: FOCUS_MAIL),
    cmd!(TentativeInvite, "Accept tentatively", "alt+y", ctx(MESSAGE_SURFACES).with(Context::Calendar).with(Context::CalendarWindow), recovery: Recovery::Window, requires: FOCUS_MAIL),
    cmd!(SaveEvent, "Save", "mod+s", ctx(CALENDAR), recovery: Recovery::Undo, requires: FOCUS_MAIL),
    cmd!(SaveAndSendEvent, "Save and send", "mod+Return", ctx(CALENDAR), alternate_bindings: &["alt+Return"], recovery: Recovery::Window, requires: FOCUS_MAIL),
    cmd!(EmailAttendees, "Email attendees", "E", ctx(CALENDAR), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(RescheduleEvent, "Reschedule", "r", ctx(CALENDAR), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ProposeTime, "Propose a time", "p", ctx(CALENDAR), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(JoinCall, "Join the call", "mod+j", ctx(CALENDAR), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(CalendarsPopover, "Calendars\u{2026}", "C", ctx(CALENDAR), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ToggleCalendar1, "Show or hide calendar 1", "1", Context::CalendarsPopover.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ToggleCalendar2, "Show or hide calendar 2", "2", Context::CalendarsPopover.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ToggleCalendar3, "Show or hide calendar 3", "3", Context::CalendarsPopover.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ToggleCalendar4, "Show or hide calendar 4", "4", Context::CalendarsPopover.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ToggleCalendar5, "Show or hide calendar 5", "5", Context::CalendarsPopover.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ToggleCalendar6, "Show or hide calendar 6", "6", Context::CalendarsPopover.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ToggleCalendar7, "Show or hide calendar 7", "7", Context::CalendarsPopover.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ToggleCalendar8, "Show or hide calendar 8", "8", Context::CalendarsPopover.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ToggleCalendar9, "Show or hide calendar 9", "9", Context::CalendarsPopover.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ShowAllCalendars, "Show all calendars", "0", Context::CalendarsPopover.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ConflictNextField, "Next field that differs", "j", Context::CalendarConflict.as_set(), alternate_bindings: &["Down"], requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ConflictPreviousField, "Previous field that differs", "k", Context::CalendarConflict.as_set(), alternate_bindings: &["Up"], requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ConflictChooseMine, "Choose this computer's", "h", Context::CalendarConflict.as_set(), alternate_bindings: &["Left"], requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(ConflictChooseTheirs, "Choose the other side's", "l", Context::CalendarConflict.as_set(), alternate_bindings: &["Right"], requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(KeepMine, "Keep mine", "1", Context::CalendarConflict.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(KeepTheirs, "Keep theirs", "2", Context::CalendarConflict.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(SaveMix, "Save the mix", "Return", Context::CalendarConflict.as_set(), requires: FOCUS_GRAPHICAL_MAIL),
    cmd!(GoToProposals, "Go to cleanup proposals", "g p", ctx(GO_SURFACES), requires: FOCUS_MAIL),
    cmd!(AcceptProposal, "Accept the cleanup", "#", Context::Proposal.as_set(), alternate_bindings: &["Delete"], destructive: true, recovery: Recovery::Undo, requires: FOCUS_MAIL),
    cmd!(DismissProposal, "Dismiss the cleanup", "-", Context::Proposal.as_set(), requires: FOCUS_MAIL),
    cmd!(NextProposal, "Next proposal", "j", Context::Proposal.as_set(), alternate_bindings: &["Down"], requires: FOCUS_MAIL),
    cmd!(PreviousProposal, "Previous proposal", "k", Context::Proposal.as_set(), alternate_bindings: &["Up"], requires: FOCUS_MAIL),
];

pub fn all() -> impl Iterator<Item = &'static CommandSpec> {
    SPECS.iter()
}

pub fn for_context(context: Context) -> impl Iterator<Item = &'static CommandSpec> {
    SPECS.iter().filter(move |spec| spec.available_in(context))
}

/// What the New control makes on a surface: `c` there, for a pointer.
pub fn new_in(context: Context) -> CommandId {
    if CALENDAR.contains(&context) {
        CommandId::NewEvent
    } else {
        CommandId::Compose
    }
}

pub fn title_in(id: CommandId, context: Context) -> &'static str {
    let calendar = matches!(context, Context::Calendar | Context::CalendarWindow);
    match id {
        CommandId::OpenMessage if calendar => "Open event",
        CommandId::Delete if calendar => "Delete event",
        CommandId::AcceptInvite if calendar => "Accept",
        CommandId::DeclineInvite if calendar => "Decline",
        _ => get(id).title,
    }
}

/// The spec for one command. Total: every [`CommandId`] has exactly one row.
pub fn get(id: CommandId) -> &'static CommandSpec {
    let spec = &SPECS[id as usize];
    debug_assert_eq!(spec.id, id, "the registry table is out of order");
    if spec.id == id {
        return spec;
    }
    SPECS
        .iter()
        .find(|spec| spec.id == id)
        .expect("every CommandId has a registry entry")
}

/// User overrides from `[keys]` are applied on top of this, not here.
pub fn lookup_binding(context: Context, binding: &str) -> Option<&'static CommandSpec> {
    lookup_binding_on(context, binding, Platform::host())
}

/// `binding` is a concrete accelerator from a key press, so the candidates are expanded, not it:
/// `ctrl+k` on a Mac must not match a `mod+k` default.
pub fn lookup_binding_on(
    context: Context,
    binding: &str,
    platform: Platform,
) -> Option<&'static CommandSpec> {
    for_context(context).find(|spec| {
        spec.bindings()
            .any(|candidate| match candidate.contains("mod+") {
                true => postio_config::keys::expand_mod(candidate, platform) == binding,
                false => candidate == binding,
            })
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionSpec {
    pub id: ActionId,
    pub title: &'static str,
    pub default_binding: Option<&'static str>,
    pub alternate_bindings: &'static [&'static str],
    pub contexts: ContextSet,
    pub destructive: bool,
    pub recovery: Recovery,
    pub requires: RequirementSet,
}

impl ActionSpec {
    pub fn available_in(&self, context: Context) -> bool {
        self.contexts.contains(context)
    }

    pub fn bindings(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.default_binding
            .into_iter()
            .chain(self.alternate_bindings.iter().copied())
    }
}

impl From<&'static CommandSpec> for ActionSpec {
    fn from(spec: &'static CommandSpec) -> Self {
        ActionSpec {
            id: ActionId::Builtin(spec.id),
            title: spec.title,
            default_binding: Some(spec.default_binding),
            alternate_bindings: spec.alternate_bindings,
            contexts: spec.contexts,
            destructive: spec.destructive,
            recovery: spec.recovery,
            requires: spec.requires,
        }
    }
}

/// `reachable` stays state-blind because `docs/keybindings.md` documents the whole vocabulary.
pub fn reachable(context: Context) -> impl Iterator<Item = ActionSpec> {
    for_context(context).map(ActionSpec::from)
}

/// For a command whose surface a platform's design does not have, so a menu item would be a key
/// that does nothing (#1571, #1573). Every surface asks this, so a platform answers once.
pub fn offered_on(action: ActionId, platform: Platform) -> bool {
    use CommandId as C;
    !matches!(
        (action, platform),
        // The Mac's sidebar lists every account's folders at once; no account strip for `g a` to
        // cycle.
        (ActionId::Builtin(C::NextScope), Platform::Apple)
            // The Mac reads mail in a web view with no contrast repair, so recolouring would break
            // the contrast floor (#1705).
            | (ActionId::Builtin(C::DarkenMessage), Platform::Apple)
            | (ActionId::Builtin(C::ContactsSync), Platform::Freedesktop)
            // AppKit's own Close takes ⌘W; the rest still has no Mac surface to draw it.
            | (
                ActionId::Builtin(
                    C::CloseWindow
                        | C::DuplicateEvent
                        | C::TentativeInvite
                        | C::SaveAndSendEvent
                        | C::EmailAttendees
                        | C::RescheduleEvent
                        | C::ProposeTime
                        | C::JoinCall
                        | C::CalendarsPopover
                        | C::ToggleCalendar1
                        | C::ToggleCalendar2
                        | C::ToggleCalendar3
                        | C::ToggleCalendar4
                        | C::ToggleCalendar5
                        | C::ToggleCalendar6
                        | C::ToggleCalendar7
                        | C::ToggleCalendar8
                        | C::ToggleCalendar9
                        | C::ShowAllCalendars
                        | C::ConflictNextField
                        | C::ConflictPreviousField
                        | C::ConflictChooseMine
                        | C::ConflictChooseTheirs
                        | C::KeepMine
                        | C::KeepTheirs
                        | C::SaveMix
                        | C::ResultsEvents
                ),
                Platform::Apple
            )
    )
}

/// `offered_on` for a command a platform withholds in one surface and keeps in another.
pub fn contexts_on(action: ActionId, platform: Platform) -> ContextSet {
    if !offered_on(action, platform) {
        return ContextSet::EMPTY;
    }
    let contexts = spec(action).map_or(ContextSet::ANY, |spec| spec.contexts);
    match (action, platform) {
        // The Mac's compose is a window already and M4 keeps one over the list, so there is
        // nothing to pop out; Calendar is why the command is still offered (#2410).
        (ActionId::Builtin(CommandId::PopOut), Platform::Apple) => {
            contexts.without(Context::Composer)
        }
        _ => contexts,
    }
}

pub fn offered_in(action: ActionId, context: Context, platform: Platform) -> bool {
    contexts_on(action, platform).contains(context)
}

/// `alt+BackSpace` is the Mac's `forget_recent` alone: the terminal reads it as back to words, so
/// Linux uses `alt+Delete` (#1825).
pub fn binding_offered_on(action: ActionId, binding: &str, platform: Platform) -> bool {
    !matches!(
        (action, binding, platform),
        (
            ActionId::Builtin(CommandId::BackToWords),
            "alt+BackSpace",
            Platform::Apple
        ) | (
            ActionId::Builtin(CommandId::ForgetRecent),
            "alt+BackSpace",
            Platform::Freedesktop
        ) | (
            ActionId::Builtin(CommandId::ForgetRecent),
            "alt+Delete",
            Platform::Apple
        ) | (
            ActionId::Builtin(CommandId::DeleteThisMessage),
            "alt+BackSpace",
            Platform::Freedesktop
        ) | (
            ActionId::Builtin(CommandId::DeleteThisMessage),
            "alt+Delete",
            Platform::Apple
        )
    )
}

pub fn reachable_in(context: Context, state: Availability) -> impl Iterator<Item = ActionSpec> {
    reachable(context).filter(move |spec| spec.requires.met_by(state))
}

pub fn every_action() -> impl Iterator<Item = ActionSpec> {
    all().map(ActionSpec::from)
}

pub fn spec(id: ActionId) -> Option<ActionSpec> {
    match id {
        ActionId::Builtin(id) => Some(ActionSpec::from(get(id))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Scope;
    use postio_config::paths::Platform;

    const NOT_ON_THE_MAC: [CommandId; 29] = [
        CommandId::DarkenMessage,
        CommandId::ResultsEvents,
        CommandId::NextScope,
        CommandId::CloseWindow,
        CommandId::DuplicateEvent,
        CommandId::TentativeInvite,
        CommandId::SaveAndSendEvent,
        CommandId::EmailAttendees,
        CommandId::RescheduleEvent,
        CommandId::ProposeTime,
        CommandId::JoinCall,
        CommandId::CalendarsPopover,
        CommandId::ToggleCalendar1,
        CommandId::ToggleCalendar2,
        CommandId::ToggleCalendar3,
        CommandId::ToggleCalendar4,
        CommandId::ToggleCalendar5,
        CommandId::ToggleCalendar6,
        CommandId::ToggleCalendar7,
        CommandId::ToggleCalendar8,
        CommandId::ToggleCalendar9,
        CommandId::ShowAllCalendars,
        CommandId::ConflictNextField,
        CommandId::ConflictPreviousField,
        CommandId::ConflictChooseMine,
        CommandId::ConflictChooseTheirs,
        CommandId::KeepMine,
        CommandId::KeepTheirs,
        CommandId::SaveMix,
    ];

    const NOT_ON_LINUX: [CommandId; 1] = [CommandId::ContactsSync];

    #[test]
    fn every_command_is_offered_on_freedesktop() {
        let scoped: Vec<CommandId> = CommandId::ALL
            .iter()
            .copied()
            .filter(|id| !offered_on(ActionId::Builtin(*id), Platform::Freedesktop))
            .collect();
        assert_eq!(
            scoped, NOT_ON_LINUX,
            "a command left Linux's menus without anyone deciding it"
        );
    }

    #[test]
    fn the_mac_is_not_offered_what_its_design_has_no_surface_for() {
        for id in NOT_ON_THE_MAC {
            assert!(
                !offered_on(ActionId::Builtin(id), Platform::Apple),
                "`{id}`"
            );
        }
        let scoped: Vec<CommandId> = CommandId::ALL
            .iter()
            .copied()
            .filter(|id| !offered_on(ActionId::Builtin(*id), Platform::Apple))
            .collect();
        assert_eq!(scoped, NOT_ON_THE_MAC);
    }

    #[test]
    fn the_mac_is_offered_pop_out_in_calendar_and_not_in_the_composer() {
        let pop_out = ActionId::Builtin(CommandId::PopOut);
        assert!(
            !offered_in(pop_out, Context::Composer, Platform::Apple),
            "compose is a window here already, so the key would do nothing"
        );
        assert!(
            offered_in(pop_out, Context::Calendar, Platform::Apple),
            "and Calendar is why the command cannot be withheld outright"
        );
        for context in [Context::Composer, Context::Calendar] {
            assert!(
                offered_in(pop_out, context, Platform::Freedesktop),
                "{context:?} on Linux"
            );
        }
    }

    #[test]
    fn no_other_command_is_withheld_in_one_surface_alone() {
        let narrowed: Vec<(CommandId, Platform)> = CommandId::ALL
            .iter()
            .copied()
            .flat_map(|id| [(id, Platform::Freedesktop), (id, Platform::Apple)])
            .filter(|(id, platform)| {
                let action = ActionId::Builtin(*id);
                offered_on(action, *platform) && contexts_on(action, *platform) != get(*id).contexts
            })
            .collect();
        assert_eq!(
            narrowed,
            vec![(CommandId::PopOut, Platform::Apple)],
            "a command lost a surface on one platform without anyone deciding it"
        );
    }

    #[test]
    fn the_table_is_ordered_like_command_id_all() {
        // `get` indexes the table by discriminant; this is what makes that safe.
        assert_eq!(SPECS.len(), CommandId::ALL.len());
        for (spec, id) in SPECS.iter().zip(CommandId::ALL) {
            assert_eq!(spec.id, *id, "registry row out of order at `{id}`");
        }
    }

    #[test]
    fn space_pages_in_a_conversation_and_shift_z_folds() {
        let keymap = crate::config::Keymap::defaults();
        assert_eq!(
            keymap.command_for(Context::Conversation, "space"),
            Some(CommandId::ScrollReaderDown.into()),
            "`space` must turn the page in a conversation -- the one-document \
             pane has nothing to fold, and this is the key a reading surface \
             is expected to page with"
        );
        assert_eq!(
            keymap.command_for(Context::Conversation, "Z"),
            Some(CommandId::ToggleFold.into()),
            "folding must keep a key: the stacked pane still folds, and \
             taking `space` away without giving it somewhere else would lose \
             a working gesture"
        );
        for key in ["Page_Down", "Page_Up"] {
            assert!(
                keymap.command_for(Context::Conversation, key).is_some(),
                "`{key}` must resolve in a conversation; the two directions \
                 serving different surfaces is what this issue found"
            );
        }
    }

    #[test]
    fn every_binding_in_the_table_is_one_the_resolver_can_parse() {
        // A default nobody can press silently costs the command its key; `postio-config` validates
        // only overrides.
        for spec in all() {
            for binding in spec.bindings() {
                assert_eq!(
                    postio_config::keys::binding_problem(binding),
                    None,
                    "`{}` for `{}`",
                    binding,
                    spec.id
                );
            }
        }
    }

    #[test]
    fn a_binding_resolves_back_to_its_command() {
        assert_eq!(
            lookup_binding(Context::List, "e").map(|spec| spec.id),
            Some(CommandId::Archive)
        );
        assert_eq!(
            lookup_binding(Context::List, "o").map(|spec| spec.id),
            Some(CommandId::OpenMessage),
            "alternate bindings resolve too"
        );
        assert_eq!(lookup_binding(Context::Composer, "e"), None);
        assert_eq!(lookup_binding(Context::List, "ctrl+alt+q"), None);
    }

    #[test]
    fn tab_belongs_to_the_pane_that_owns_it() {
        // Panes that own Tab for their own purpose keep it (#494).
        assert_eq!(lookup_binding(Context::Composer, "tab"), None);
        assert_eq!(lookup_binding(Context::Search, "tab"), None);
    }

    type ThreadKey = (
        &'static str,
        &'static str,
        &'static [&'static str],
        &'static [Context],
    );

    const THREAD_KEYS: &[ThreadKey] = &[
        (
            "expand_thread",
            "Right",
            &[],
            &[Context::List, Context::Results, Context::Filtered],
        ),
        (
            "collapse_thread",
            "Left",
            &[],
            &[Context::List, Context::Results, Context::Filtered],
        ),
        (
            "next_in_thread",
            "]",
            &["n", "alt+Down"],
            &[Context::List, Context::Conversation, Context::Reader],
        ),
        (
            "prev_in_thread",
            "[",
            &["p", "alt+Up"],
            &[Context::List, Context::Conversation, Context::Reader],
        ),
        ("first_in_thread", "{", &[], &[Context::Reader]),
        ("latest_in_thread", "}", &[], &[Context::Reader]),
        (
            "first_unread_in_thread",
            "g u",
            &[],
            &[Context::Reader, Context::Outline],
        ),
        ("outline_first_unread", "u", &[], &[Context::Outline]),
        (
            "thread_outline",
            "alt+t",
            &[],
            &[Context::Reader, Context::List],
        ),
        ("thread_menu", "alt+period", &[], &[Context::Reader]),
        (
            "reply_to_latest",
            "alt+e",
            &[],
            &[
                Context::List,
                Context::Reader,
                Context::Results,
                Context::Composer,
            ],
        ),
        (
            "mute_thread",
            "m",
            &[],
            &[Context::List, Context::Reader, Context::Results],
        ),
        ("split_thread", "alt+shift+s", &[], &[Context::Reader]),
        (
            "move_this_message",
            "alt+v",
            &[],
            &[Context::Reader, Context::List, Context::Results],
        ),
        (
            "delete_this_message",
            "alt+BackSpace",
            &["alt+Delete"],
            &[Context::Reader, Context::List, Context::Results],
        ),
        ("forward_what_1", "1", &[], &[Context::ForwardChooser]),
        ("forward_what_2", "2", &[], &[Context::ForwardChooser]),
        ("forward_what_3", "3", &[], &[Context::ForwardChooser]),
        ("show_newer", "mod+shift+Down", &[], &[Context::Composer]),
        ("expand_quoted", "mod+shift+q", &[], &[Context::Composer]),
    ];

    #[test]
    fn each_thread_command_has_its_key_and_its_contexts() {
        let mut problems = Vec::new();
        for (name, key, alternates, contexts) in THREAD_KEYS {
            let Ok(id) = name.parse::<CommandId>() else {
                problems.push(format!("`{name}` is not a command"));
                continue;
            };
            let spec = get(id);
            if spec.default_binding != *key {
                problems.push(format!("`{name}` is on `{}`", spec.default_binding));
            }
            if spec.alternate_bindings != *alternates {
                problems.push(format!("`{name}` alternates {:?}", spec.alternate_bindings));
            }
            for context in Context::ALL {
                if spec.available_in(*context) != contexts.contains(context) {
                    problems.push(format!(
                        "`{name}` reachable in {context} is {}",
                        !contexts.contains(context)
                    ));
                }
            }
        }
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }

    #[test]
    fn right_and_left_expand_and_collapse_where_they_used_to_open_and_go_back() {
        for context in [Context::List, Context::Results, Context::Filtered] {
            assert_eq!(
                lookup_binding(context, "Right").map(|spec| spec.id),
                Some(CommandId::ExpandThread),
                "Right in {context}"
            );
            assert_eq!(
                lookup_binding(context, "Left").map(|spec| spec.id),
                Some(CommandId::CollapseThread),
                "Left in {context}"
            );
        }
        assert!(
            !get(CommandId::OpenMessage)
                .bindings()
                .any(|key| key == "Right")
        );
        assert!(!get(CommandId::PrevView).bindings().any(|key| key == "Left"));
        assert_eq!(
            lookup_binding(Context::List, "Return").map(|spec| spec.id),
            Some(CommandId::OpenMessage)
        );
        assert_eq!(
            lookup_binding(Context::List, "o").map(|spec| spec.id),
            Some(CommandId::OpenMessage)
        );
    }

    #[test]
    fn archive_thread_is_gone() {
        assert!("archive_thread".parse::<CommandId>().is_err());
    }

    #[test]
    fn no_two_commands_share_a_key_in_any_context() {
        let mut problems = Vec::new();
        for (frontend, platform) in [
            (Frontend::Terminal, Platform::Freedesktop),
            (Frontend::Focus, Platform::Freedesktop),
            (Frontend::Focus, Platform::Apple),
        ] {
            let keymap =
                crate::config::Keymap::resolve_on(&postio_config::KeyBindings::default(), platform);
            let state = Availability {
                frontend,
                ..Availability::open(Scope::Account(postio_model::AccountId::new(1)))
            };
            for context in Context::ALL {
                let mut seen: std::collections::BTreeMap<String, CommandId> =
                    std::collections::BTreeMap::new();
                for action in reachable_in(*context, state) {
                    let Some(id) = action.id.builtin() else {
                        continue;
                    };
                    for binding in keymap.bindings(id) {
                        if let Some(other) = seen.insert(binding.clone(), id)
                            && other != id
                        {
                            problems.push(format!(
                                "{frontend:?} on {platform:?}, {context}: `{binding}` is both `{other}` and `{id}`"
                            ));
                        }
                    }
                }
            }
        }
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }

    #[test]
    fn delete_this_message_leaves_alt_backspace_to_the_terminals_back_to_words() {
        let id = ActionId::Builtin(CommandId::DeleteThisMessage);
        assert!(binding_offered_on(id, "alt+BackSpace", Platform::Apple));
        assert!(!binding_offered_on(
            id,
            "alt+BackSpace",
            Platform::Freedesktop
        ));
        assert!(binding_offered_on(id, "alt+Delete", Platform::Freedesktop));
        assert!(!binding_offered_on(id, "alt+Delete", Platform::Apple));
    }

    #[test]
    fn reply_to_latest_does_not_take_the_composers_external_editor_key() {
        assert_eq!(
            lookup_binding(Context::Composer, "alt+e").map(|spec| spec.id),
            Some(CommandId::ReplyToLatest)
        );
        assert_eq!(
            get(CommandId::EditExternally).default_binding,
            "mod+shift+e"
        );
        assert_eq!(
            get(CommandId::EditExternally).alternate_bindings,
            ["alt+shift+e"],
            "the terminal's editor key must stay one a legacy terminal delivers"
        );
    }

    #[test]
    fn the_forward_chooser_and_the_outline_have_contexts_of_their_own() {
        for key in ["1", "2", "3"] {
            assert_ne!(
                lookup_binding(Context::ForwardChooser, key).map(|spec| spec.id),
                lookup_binding(Context::Picker, key).map(|spec| spec.id),
            );
        }
        assert_eq!(
            lookup_binding(Context::Outline, "/").map(|spec| spec.id),
            Some(CommandId::Search)
        );
        assert_eq!(
            lookup_binding(Context::Outline, "u").map(|spec| spec.id),
            Some(CommandId::OutlineFirstUnread)
        );
        assert_eq!(
            lookup_binding(Context::Reader, "u").map(|spec| spec.id),
            Some(CommandId::PrevView)
        );
    }

    #[test]
    fn titles_read_as_palette_rows() {
        for spec in all() {
            let first = spec.title.chars().next().expect("non-empty title");
            assert!(
                first.is_uppercase(),
                "`{}` should be Sentence case for the palette",
                spec.title
            );
            assert!(
                !spec.title.ends_with('.'),
                "`{}` ends in a period",
                spec.title
            );
        }
    }

    /// The vocabulary says Thread, never Conversation, in both title and id (#2171).
    #[test]
    fn no_command_says_conversation() {
        for spec in all() {
            for word in [spec.title, spec.id.as_str()] {
                assert!(
                    !word.to_lowercase().contains("conversation"),
                    "`{word}` says conversation; Postio says thread"
                );
            }
        }
    }

    // -- spec 014: compose formatting, the now phase (`data-model.md`) ----

    /// Every **Now** row of spec 014's registry table: id, title, keys.
    const FORMATTING_NOW: [(CommandId, &str, &str, &[&str]); 19] = [
        (CommandId::Heading1, "Heading 1", "mod+alt+1", &["alt+1"]),
        (CommandId::Heading2, "Heading 2", "mod+alt+2", &["alt+2"]),
        (CommandId::Heading3, "Heading 3", "mod+alt+3", &["alt+3"]),
        (CommandId::Heading4, "Heading 4", "mod+alt+4", &["alt+4"]),
        (CommandId::Heading5, "Heading 5", "mod+alt+5", &["alt+5"]),
        (CommandId::Heading6, "Heading 6", "mod+alt+6", &["alt+6"]),
        (
            CommandId::NormalText,
            "Normal text",
            "mod+alt+0",
            &["alt+0"],
        ),
        (
            CommandId::Strikethrough,
            "Strikethrough",
            "mod+shift+s",
            &["alt+asciitilde"],
        ),
        (
            CommandId::InlineCode,
            "Inline code",
            "mod+e",
            &["alt+grave"],
        ),
        (CommandId::CodeBlock, "Code block", "mod+alt+c", &["alt+C"]),
        (CommandId::TaskList, "Task list", "mod+shift+6", &["alt+t"]),
        (
            CommandId::ToggleTask,
            "Done or not done",
            "mod+alt+x",
            &["alt+X"],
        ),
        (
            CommandId::Indent,
            "Indent",
            "mod+bracketright",
            &["alt+greater"],
        ),
        (
            CommandId::Outdent,
            "Outdent",
            "mod+bracketleft",
            &["alt+less"],
        ),
        (
            CommandId::Divider,
            "Divider",
            "mod+alt+minus",
            &["alt+minus"],
        ),
        (CommandId::Table, "Table", "mod+shift+t", &["alt+bar"]),
        (
            CommandId::ClearFormatting,
            "Clear formatting",
            "mod+backslash",
            &["alt+backslash"],
        ),
        (
            CommandId::ToggleMarkdownSource,
            "Edit as Markdown or rich text",
            "mod+alt+s",
            &[],
        ),
        (
            CommandId::AttachRemoteImage,
            "Download and attach image",
            "mod+alt+i",
            &["alt+I"],
        ),
    ];

    #[test]
    fn every_now_phase_formatting_command_is_registered_as_the_spec_says() {
        for (id, title, default, alternates) in FORMATTING_NOW {
            let spec = get(id);
            assert_eq!(spec.title, title, "`{id}`");
            assert_eq!(spec.default_binding, default, "`{id}`");
            assert_eq!(spec.alternate_bindings, alternates, "`{id}`");
            assert_eq!(spec.contexts, Context::Composer.as_set(), "`{id}`");
            assert_eq!(spec.recovery, Recovery::None, "`{id}`");
            assert!(!spec.destructive, "`{id}`");
            let expected = if id == CommandId::ToggleMarkdownSource {
                GRAPHICAL_MAIL
            } else {
                MAIL
            };
            assert_eq!(spec.requires, expected, "`{id}`");
        }
    }

    #[test]
    fn line_break_is_shift_return_in_the_graphical_composer_only() {
        let spec = get(CommandId::LineBreak);
        assert_eq!(spec.title, "Line break");
        assert_eq!(spec.default_binding, "shift+Return");
        assert!(spec.alternate_bindings.is_empty());
        assert_eq!(spec.contexts, Context::Composer.as_set());
        assert_eq!(
            spec.requires, GRAPHICAL_MAIL,
            "the terminal cannot offer it"
        );
    }

    #[test]
    fn formatting_opens_the_picker_in_the_graphical_composer() {
        let spec = get(CommandId::Formatting);
        assert_eq!(spec.title, "Formatting");
        assert_eq!(spec.default_binding, "mod+alt+f");
        assert_eq!(spec.alternate_bindings, &["alt+F"]);
        assert_eq!(spec.contexts, Context::Composer.as_set());
        assert_eq!(
            spec.requires, GRAPHICAL_MAIL,
            "a picker the terminal cannot draw"
        );
    }

    #[test]
    fn code_language_opens_its_picker_in_the_graphical_composer() {
        let spec = get(CommandId::CodeLanguage);
        assert_eq!(spec.title, "Code language");
        assert_eq!(spec.default_binding, "mod+alt+C");
        assert_eq!(spec.contexts, Context::Composer.as_set());
        assert_eq!(
            spec.requires, GRAPHICAL_MAIL,
            "a picker the terminal cannot draw"
        );
    }

    #[test]
    fn the_table_pickers_ten_live_only_in_its_context() {
        for (id, title, key) in [
            (CommandId::TableRowBelow, "Add row below", "1"),
            (CommandId::TableRowAbove, "Add row above", "2"),
            (CommandId::TableColumnRight, "Add column right", "3"),
            (CommandId::TableColumnLeft, "Add column left", "4"),
            (CommandId::TableDeleteRow, "Delete row", "5"),
            (CommandId::TableDeleteColumn, "Delete column", "6"),
            (CommandId::TableAlignLeft, "Align column left", "l"),
            (CommandId::TableAlignCenter, "Align column center", "c"),
            (CommandId::TableAlignRight, "Align column right", "r"),
            (CommandId::TableDelete, "Delete table", "Delete"),
        ] {
            let spec = get(id);
            assert_eq!((spec.title, spec.default_binding), (title, key), "{id}");
            assert_eq!(spec.contexts, Context::TablePicker.as_set(), "{id}");
            assert_eq!(
                spec.requires, GRAPHICAL_MAIL,
                "{id}: a picker the terminal cannot draw"
            );
            assert_eq!(
                lookup_binding(Context::TablePicker, key).map(|spec| spec.id),
                Some(id),
                "{key} in the table picker"
            );
        }
    }

    #[test]
    fn paste_markdown_is_mod_alt_v_in_the_graphical_composer() {
        let spec = get(CommandId::PasteMarkdown);
        assert_eq!(spec.title, "Paste as Markdown");
        assert_eq!(spec.default_binding, "mod+alt+v");
        assert_eq!(spec.alternate_bindings, &["alt+V"]);
        assert_eq!(spec.contexts, Context::Composer.as_set());
        assert_eq!(
            spec.requires, GRAPHICAL_MAIL,
            "the terminal's body is Markdown already"
        );
    }

    #[test]
    fn the_picker_frame_answers_every_digit() {
        for (id, digit) in [
            (CommandId::PickerChoose0, "0"),
            (CommandId::PickerChoose1, "1"),
            (CommandId::PickerChoose4, "4"),
            (CommandId::PickerChoose5, "5"),
            (CommandId::PickerChoose9, "9"),
        ] {
            let spec = get(id);
            assert_eq!(spec.title, format!("Choose option {digit}"));
            assert_eq!(spec.default_binding, digit);
            assert_eq!(spec.contexts, Context::Picker.as_set());
            assert_eq!(spec.requires, FOCUS_MAIL);
        }
    }
}

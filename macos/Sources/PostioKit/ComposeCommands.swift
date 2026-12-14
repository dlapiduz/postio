import Foundation
import PostioFFI

/// Registry commands drawn in the Message and Format menus reached nothing until an id turned into
/// a call. A draft is in a window this frontend owns, unsaved and unknown to the store, so these
/// are `Intercepted` and the coverage sweep counts them as answered. The four verbs that write: the
/// controller's, named for the toolbar's compose button and its tip.
public enum WritingCommand {
    public static let compose = "compose"
    public static let reply = "reply"
    public static let replyAll = "reply_all"
    public static let forward = "forward"
}

@MainActor
public enum ComposeCommands {
    /// Edits of the document, which the native surface asks `EditorDoc` for.
    nonisolated private static let marks = [
        "bold", "italic", "heading_1", "heading_2", "heading_3", "heading_4", "heading_5",
        "heading_6", "normal_text", "bullet_list", "numbered_list", "quote_block", "strikethrough",
        "inline_code", "code_block", "task_list", "toggle_task", "indent", "outdent", "divider",
        "clear_formatting", "line_break",
    ]

    /// The table picker's rows, in `Context::TablePicker`; each is an edit of the cell at the caret.
    nonisolated public static let tableRows = [
        "table_row_below", "table_row_above", "table_column_right", "table_column_left",
        "table_delete_row", "table_delete_column", "table_align_left", "table_align_center",
        "table_align_right", "table_delete",
    ]

    /// Held against the registry by `ComposeCommandsTests`: an id that is not a Composer command is
    /// a menu item that does the wrong thing.
    nonisolated public static var handled: [String] {
        marks + tableRows + ["table",
            "toggle_markdown_source", "attach_remote_image", "insert_link", "copy_fields", "send", "save_draft", "discard_draft",
            "attach_file", "schedule_send", "insert_image", "remind_if_no_reply", "paste_markdown",
            "code_language", "formatting",
        ]
    }

    /// `false` means not mine: `archive` in a compose window is the list's and must be left alone.
    /// `session` and `pasteboardText` are AppKit's or optional so the decision stays testable.
    @discardableResult
    public static func run(
        _ id: String,
        on composer: ComposeModel,
        through session: PostioSession?,
        pasteboardText: () -> String? = { nil }
    ) -> Bool {
        if id == "back" {
            guard composer.subjectSuggestion != nil else { return false }
            composer.dismissSubjectSuggestion()
            return true
        }
        if id == "attach_remote_image" {
            let key = KeyCapSpelling.cap(session?.binding(for: id)) ?? ""
            composer.attachRemote(nil, key: key, through: session)
            return true
        }
        if id == "toggle_markdown_source" {
            composer.toggleSource()
            return true
        }
        if id == "paste_markdown" {
            guard let text = pasteboardText(), !text.isEmpty else { return true }
            if composer.sourceShown {
                composer.pasteIntoSource(text)
            } else {
                composer.wantsPasteMarkdown(text)
            }
            return true
        }
        if id == "code_language" {
            composer.wantsCodeLanguage()
            return true
        }
        if id == "formatting" {
            composer.wantsFormatting()
            return true
        }
        if composer.formatSource(id) { return true }
        if id == "table" {
            composer.wantsTable()
            return true
        }
        if marks.contains(id) || tableRows.contains(id) {
            composer.applyMark(id)
            return true
        }
        switch id {
        case "insert_link":
            // A command cannot put up a sheet: this only says one is wanted.
            composer.wantsLink = true
        case "copy_fields":
            composer.toggleCopyFields()
        case "send":
            guard let session else { return true }
            composer.send(through: session)
        case "save_draft":
            guard let session else { return true }
            composer.save(through: session)
        case "discard_draft":
            composer.wantsDiscard = true
        case "attach_file":
            composer.wantsAttachment = true
        case "schedule_send":
            composer.wantsSchedule = true
        case "remind_if_no_reply":
            composer.wantsRemind = true
        case "insert_image":
            composer.askForImage()
        default:
            return false
        }
        return true
    }
}

import AppKit
import PostioKit

/// Looks only at the responder: the old check asked whether the window had a field editor, which is
/// true for every responder once any text field (the toolbar search box) has been focused, so every
/// bare-character binding was refused. In `PostioKit` rather than beside the monitor because the
/// executable target is unreachable by tests.
public enum TypingResponder {
    public static func isTyping(_ responder: NSResponder?) -> Bool {
        guard let responder else { return false }
        // A text view nobody can type into (the Source surface's) takes no characters, so its keys
        // are commands.
        if let text = responder as? NSTextView, !text.isEditable { return false }
        if responder is NSTextInputClient { return true }
        // `NSTextField` is an `NSControl`, not an input client, in the moment before its editor is
        // installed.
        if responder is NSTextField { return true }
        return false
    }
}

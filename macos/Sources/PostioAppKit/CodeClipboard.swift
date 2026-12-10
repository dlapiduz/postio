import AppKit

/// Writes a one-time code exactly as detected: no label, quotes or surrounding text.
@MainActor
public enum CodeClipboard {
    public static func copy(_ code: String, to pasteboard: NSPasteboard = .general) {
        pasteboard.clearContents()
        pasteboard.setString(code, forType: .string)
    }
}

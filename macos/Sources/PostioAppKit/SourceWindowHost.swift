import AppKit
import PostioKit

/// What the Source surface asks of a window: the pasteboard, a place to save, a key file to read,
/// the find bar of the text in front. A file is written or read only through a panel the person
/// used.
@MainActor
public final class SourceWindowHost: SourceHost {
    public init() {}

    public func copy(_ text: String) {
        let pasteboard = NSPasteboard.general
        pasteboard.clearContents()
        pasteboard.setString(text, forType: .string)
    }

    public func chooseSaveLocation(
        suggested: String, completion: @escaping @MainActor (String?) -> Void
    ) {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = suggested
        panel.canCreateDirectories = true
        present(panel) { completion($0?.path) }
    }

    public func chooseKeyFile(prompt: String, completion: @escaping @MainActor (String?) -> Void) {
        let panel = NSOpenPanel()
        panel.message = prompt
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        present(panel) { completion($0?.path) }
    }

    public func findInText() {
        guard let text = NSApp.keyWindow?.firstResponder as? NSTextView else { return }
        let item = NSMenuItem()
        item.tag = Int(NSFindPanelAction.showFindPanel.rawValue)
        text.performFindPanelAction(item)
    }

    private func present(_ panel: NSSavePanel, done: @escaping @MainActor (URL?) -> Void) {
        let finish: (NSApplication.ModalResponse) -> Void = { response in
            MainActor.assumeIsolated { done(response == .OK ? panel.url : nil) }
        }
        if let window = NSApp.keyWindow {
            panel.beginSheetModal(for: window, completionHandler: finish)
        } else {
            panel.begin(completionHandler: finish)
        }
    }
}

import AppKit
import PostioKit
import SwiftUI

public struct MarkdownSourceEditor: NSViewRepresentable {
    private let model: ComposeModel

    public init(model: ComposeModel) {
        self.model = model
    }

    public func makeCoordinator() -> Coordinator { Coordinator(model: model) }

    public func makeNSView(context: Context) -> NSScrollView {
        let scroll = NSTextView.scrollableTextView()
        scroll.drawsBackground = false
        guard let text = scroll.documentView as? NSTextView else { return scroll }
        text.delegate = context.coordinator
        text.isRichText = false
        text.allowsUndo = true
        text.drawsBackground = false
        text.font = Coordinator.font
        text.textContainerInset = NSSize(width: 15, height: 14)
        text.isAutomaticQuoteSubstitutionEnabled = false
        text.isAutomaticDashSubstitutionEnabled = false
        text.isAutomaticTextReplacementEnabled = false
        text.setAccessibilityLabel("Message body, as Markdown")
        context.coordinator.put(into: text)
        DispatchQueue.main.async { text.window?.makeFirstResponder(text) }
        return scroll
    }

    public func updateNSView(_ scroll: NSScrollView, context: Context) {
        context.coordinator.model = model
        guard let text = scroll.documentView as? NSTextView,
              context.coordinator.revision != model.sourceRevision
        else { return }
        context.coordinator.put(into: text)
    }

    @MainActor
    public final class Coordinator: NSObject, NSTextViewDelegate {
        static let font = NSFont.monospacedSystemFont(ofSize: 14, weight: .regular)
        var model: ComposeModel
        private(set) var revision = -1
        private var putting = false

        init(model: ComposeModel) { self.model = model }

        func put(into view: NSTextView) {
            putting = true
            defer { putting = false }
            revision = model.sourceRevision
            if view.string != model.sourceText {
                view.string = model.sourceText
            }
            view.setSelectedRange(model.sourceSelection)
            view.scrollRangeToVisible(model.sourceSelection)
            style(view)
        }

        public func textView(
            _ view: NSTextView, shouldChangeTextIn range: NSRange, replacementString text: String?
        ) -> Bool {
            guard let text, !putting else { return true }
            switch QuoteChip.change(in: view.string as NSString, range: range, replacement: text) {
            case .allow:
                return true
            case .refuse:
                NSSound.beep()
                return false
            case let .replace(wider, with: typed):
                if view.shouldChangeText(in: wider, replacementString: nil) {
                    view.textStorage?.replaceCharacters(in: wider, with: typed)
                    view.didChangeText()
                }
                return false
            }
        }

        public func textDidChange(_ notification: Notification) {
            guard !putting, let view = notification.object as? NSTextView else { return }
            model.sourceChanged(view.string)
            style(view)
        }

        public func textViewDidChangeSelection(_ notification: Notification) {
            guard !putting, let view = notification.object as? NSTextView else { return }
            model.sourceSelection = view.selectedRange()
        }

        private func style(_ view: NSTextView) {
            guard let storage = view.textStorage else { return }
            let all = NSRange(location: 0, length: storage.length)
            storage.beginEditing()
            storage.setAttributes([.font: Self.font, .foregroundColor: NSColor.labelColor], range: all)
            for line in QuoteChip.lines(in: storage.string as NSString) {
                storage.addAttributes(
                    [
                        .foregroundColor: NSColor.secondaryLabelColor,
                        .backgroundColor: NSColor.quaternaryLabelColor,
                        .font: NSFont.systemFont(ofSize: 13),
                    ], range: line)
                storage.addAttribute(.foregroundColor, value: NSColor.clear, range: NSRange(location: line.location, length: 1))
            }
            storage.endEditing()
        }
    }
}

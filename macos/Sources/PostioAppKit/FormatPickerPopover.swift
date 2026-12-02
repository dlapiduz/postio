import AppKit
import PostioFFI
import PostioKit
import SwiftUI

/// An `NSPopover` anchored at the caret, as `CodeLanguagePopover`'s.
@MainActor
public final class FormatPickerPopover: NSObject, NSPopoverDelegate, NSSearchFieldDelegate, NSTextViewDelegate {
    private let model: FormatPickerModel
    private let runCommand: (String) -> Void
    private let popover = NSPopover()
    private let field = NSSearchField()
    private let hosting: NSHostingController<FormatPickerView<PickerFieldHost>>
    private let controller = NSViewController()

    public var isShown: Bool { popover.isShown }

    public init(model: FormatPickerModel, runCommand: @escaping (String) -> Void) {
        self.model = model
        self.runCommand = runCommand
        let field = field
        hosting = NSHostingController(
            rootView: FormatPickerView(model: model, onCommand: runCommand) {
                PickerFieldHost(field: field)
            })
        super.init()
        hosting.sizingOptions = []

        field.delegate = self
        field.sendsSearchStringImmediately = true
        field.focusRingType = .none
        field.controlSize = .large
        field.font = .systemFont(ofSize: 14)
        field.placeholderString = "Filter"

        controller.view = hosting.view
        popover.contentViewController = controller
        popover.behavior = .transient
        popover.animates = false
        popover.delegate = self
    }

    public func show(relativeTo rect: NSRect, of view: NSView) {
        guard view.window != nil else { return }
        field.stringValue = ""
        resize()
        popover.show(relativeTo: rect, of: view, preferredEdge: view.isFlipped ? .maxY : .minY)
        popover.contentViewController?.view.window?.makeFirstResponder(field)
    }

    public func close() {
        guard popover.isShown else { return }
        popover.performClose(nil)
    }

    private func resize() {
        measure()
        DispatchQueue.main.async { [weak self] in self?.measure() }
    }

    private func measure() {
        hosting.view.layoutSubtreeIfNeeded()
        let fitting = hosting.sizeThatFits(in: NSSize(width: PickerMetrics.width, height: 10_000))
        let height = fitting.height > 0 ? ceil(fitting.height) : 240
        popover.contentSize = NSSize(width: PickerMetrics.width, height: height)
    }

    public func popoverDidClose(_ notification: Notification) {
        model.close()
    }

    public func controlTextDidChange(_ obj: Notification) {
        guard let field = obj.object as? NSTextField else { return }
        model.typed(field.stringValue)
        resize()
    }

    public func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        switch selector {
        case #selector(NSResponder.moveUp(_:)):
            model.move(by: -1)
        case #selector(NSResponder.moveDown(_:)):
            model.move(by: 1)
        case #selector(NSResponder.insertNewline(_:)):
            if let command = model.confirm() { runCommand(command) }
        case #selector(NSResponder.cancelOperation(_:)):
            close()
        default:
            return false
        }
        return true
    }

    public func textView(
        _ textView: NSTextView, shouldChangeTextIn range: NSRange, replacementString text: String?
    ) -> Bool {
        guard textView.string.isEmpty, let text, text.count == 1, let digit = Int(text) else {
            return true
        }
        if let command = model.chooseNumber(digit) { runCommand(command) }
        return false
    }
}

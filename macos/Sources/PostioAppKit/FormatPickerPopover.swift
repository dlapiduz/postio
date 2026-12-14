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

/// The table picker over the cell at the caret. It has no field: a key is a row by the keymap's
/// `Context::TablePicker`, so a rebinding reaches it, and arrows, Return and Escape browse.
@MainActor
public final class TablePickerPopover: NSObject, NSPopoverDelegate {
    private let model: FormatPickerModel
    private let runCommand: (String) -> Void
    private let popover = NSPopover()
    private let keys = PickerKeys()
    private let hosting: NSHostingController<FormatPickerView<EmptyView>>

    public init(
        model: FormatPickerModel, resolve: @escaping (NSEvent) -> String?,
        runCommand: @escaping (String) -> Void
    ) {
        self.model = model
        self.runCommand = runCommand
        hosting = NSHostingController(
            rootView: FormatPickerView(model: model, onCommand: runCommand) { EmptyView() })
        super.init()
        hosting.sizingOptions = []
        keys.addSubview(hosting.view)
        hosting.view.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            hosting.view.leadingAnchor.constraint(equalTo: keys.leadingAnchor),
            hosting.view.trailingAnchor.constraint(equalTo: keys.trailingAnchor),
            hosting.view.topAnchor.constraint(equalTo: keys.topAnchor),
            hosting.view.bottomAnchor.constraint(equalTo: keys.bottomAnchor),
        ])
        keys.onKey = { [weak self] event in self?.key(event, resolve: resolve) ?? false }
        let controller = NSViewController()
        controller.view = keys
        popover.contentViewController = controller
        popover.behavior = .transient
        popover.animates = false
        popover.delegate = self
    }

    public func show(relativeTo rect: NSRect, of view: NSView) {
        guard view.window != nil else { return }
        hosting.view.layoutSubtreeIfNeeded()
        let fitting = hosting.sizeThatFits(in: NSSize(width: PickerMetrics.width, height: 10_000))
        popover.contentSize = NSSize(
            width: PickerMetrics.width, height: fitting.height > 0 ? ceil(fitting.height) : 360)
        popover.show(relativeTo: rect, of: view, preferredEdge: view.isFlipped ? .maxY : .minY)
        popover.contentViewController?.view.window?.makeFirstResponder(keys)
    }

    public func popoverDidClose(_ notification: Notification) {
        model.close()
    }

    private func key(_ event: NSEvent, resolve: (NSEvent) -> String?) -> Bool {
        switch event.keyCode {
        case 126: model.move(by: -1)
        case 125: model.move(by: 1)
        case 36, 76:
            if let command = model.confirm() { finish(command) }
        case 53: popover.performClose(nil)
        default:
            guard let command = resolve(event) else { return false }
            model.close()
            finish(command)
        }
        return true
    }

    private func finish(_ command: String) {
        popover.performClose(nil)
        runCommand(command)
    }
}

private final class PickerKeys: NSView {
    var onKey: (NSEvent) -> Bool = { _ in false }

    override var acceptsFirstResponder: Bool { true }

    override func keyDown(with event: NSEvent) {
        if !onKey(event) { super.keyDown(with: event) }
    }
}

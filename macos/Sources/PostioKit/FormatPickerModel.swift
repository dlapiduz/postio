import Foundation
import Observation
import PostioFFI

@MainActor
public protocol FormatPickerEngine: AnyObject {
    func formatPicker(filter: String) -> FormatPickerViewFfi
}

extension ComposeSurfaceModel: FormatPickerEngine {}

/// The table picker's rows have no filter: its keys are its own (`Context::TablePicker`).
@MainActor
public final class TablePickerEngine: FormatPickerEngine {
    private let surface: ComposeSurfaceModel

    public init(surface: ComposeSurfaceModel) {
        self.surface = surface
    }

    public func formatPicker(filter _: String) -> FormatPickerViewFfi {
        surface.tablePicker() ?? FormatPickerViewFfi(title: "", actsOn: "", groups: [], empty: nil)
    }
}

/// The command is the caller's to run: this only browses and filters, never deciding to apply.
@MainActor
@Observable
public final class FormatPickerModel {
    public private(set) var isOpen = false
    public private(set) var typed = ""
    public private(set) var title = ""
    public private(set) var actsOn = ""
    public private(set) var groups: [FormatGroupFfi] = []
    public private(set) var empty: String?
    public private(set) var highlighted: Int?

    @ObservationIgnored private let engine: FormatPickerEngine
    @ObservationIgnored private let keyCap: (String) -> String?

    public init(engine: FormatPickerEngine, keyCap: @escaping (String) -> String? = { _ in nil }) {
        self.engine = engine
        self.keyCap = keyCap
    }

    public func cap(for command: String) -> String? { keyCap(command) }

    /// The toolkit's popover closes itself through this; `close()` runs from either side.
    @ObservationIgnored public var closed: (() -> Void)?

    public var rows: [FormatRowFfi] { groups.flatMap(\.rows) }

    public func open() {
        isOpen = true
        typed = ""
        refresh()
    }

    public func close() {
        let was = isOpen
        isOpen = false
        typed = ""
        groups = []
        empty = nil
        highlighted = nil
        if was { closed?() }
    }

    public func typed(_ text: String) {
        guard isOpen, text != typed else { return }
        typed = text
        refresh()
    }

    public func move(by delta: Int) {
        guard isOpen, !rows.isEmpty else { return }
        let next: Int
        if let highlighted {
            next = min(max(highlighted + delta, 0), rows.count - 1)
        } else {
            next = delta > 0 ? 0 : rows.count - 1
        }
        highlighted = next
    }

    public func confirm() -> String? {
        guard isOpen, let highlighted, rows.indices.contains(highlighted) else { return nil }
        return take(rows[highlighted])
    }

    public func choose(_ index: Int) -> String? {
        guard isOpen, rows.indices.contains(index) else { return nil }
        highlighted = index
        return take(rows[index])
    }

    /// `0`–`6` while the field is empty: Normal text and Heading 1–6, by identity not position.
    public func chooseNumber(_ number: Int) -> String? {
        guard isOpen, typed.isEmpty, (0...6).contains(number) else { return nil }
        let command = number == 0 ? "normal_text" : "heading_\(number)"
        guard let row = rows.first(where: { $0.command == command }) else { return nil }
        return take(row)
    }

    private func take(_ row: FormatRowFfi) -> String? {
        guard row.unavailable == nil else { return nil }
        close()
        return row.command
    }

    private func refresh() {
        let view = engine.formatPicker(filter: typed)
        title = view.title
        actsOn = view.actsOn
        groups = view.groups
        empty = view.empty
        highlighted = rows.isEmpty ? nil : 0
    }
}

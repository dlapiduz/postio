import Foundation
import Observation
import PostioFFI

public protocol RulesListEngine: AnyObject {
    func focusRulesPoint(_ index: UInt32)
    func invoke(_ id: String)
    func binding(for command: String) -> String?
}

@MainActor
@Observable
public final class RulesListModel {
    public private(set) var view: RulesListFfi?
    @ObservationIgnored private let engine: RulesListEngine

    public init(engine: RulesListEngine) {
        self.engine = engine
    }

    public var isOpen: Bool { view != nil }

    public var footer: [FocusHintRow.Hint] {
        (view?.footer ?? []).compactMap { hint in
            KeyCapSpelling.cap(hint.key).map { FocusHintRow.Hint(cap: $0, label: hint.label) }
        }
    }

    @discardableResult
    public func apply(_ event: UiEvent) -> Bool {
        guard case let .focusRulesList(next) = event else { return false }
        view = next
        return true
    }

    public func point(_ row: Int) {
        guard isOpen, row >= 0 else { return }
        engine.focusRulesPoint(UInt32(row))
    }

    public func press(row: Int, command: String) {
        point(row)
        engine.invoke(command)
    }

    public func back() {
        engine.invoke("back")
    }
}

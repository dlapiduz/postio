import Observation
import PostioFFI

public protocol TodayEngine: AnyObject {
    func focusTodayPoint(_ index: UInt32)
    func invoke(_ id: String)
}

extension PostioSession: TodayEngine {}

@MainActor
@Observable
public final class TodayModel {
    public private(set) var screen: TodayScreenFfi?

    @ObservationIgnored private let engine: TodayEngine

    public init(engine: TodayEngine) {
        self.engine = engine
    }

    public var isOpen: Bool { screen != nil }

    public var footer: [FocusHintRow.Hint] {
        (screen?.footer ?? []).compactMap { hint in
            KeyCapSpelling.cap(hint.key).map { FocusHintRow.Hint(cap: $0, label: hint.label) }
        }
    }

    @discardableResult
    public func apply(_ event: UiEvent) -> Bool {
        switch event {
        case let .focusToday(next):
            screen = next
            return true
        case .focusCloseSurface(.today):
            screen = nil
            return true
        default:
            return false
        }
    }

    public func point(_ index: UInt32) {
        guard screen != nil else { return }
        engine.focusTodayPoint(index)
    }

    public func open(_ index: UInt32) {
        guard screen != nil else { return }
        engine.focusTodayPoint(index)
        engine.invoke("open_message")
    }
}

import Observation
import PostioFFI

public protocol CalendarEngine: AnyObject {
    func focusCalendarWidth(_ width: Double)
    func focusCalendarPick(_ id: String)
    func focusCalendarPickDay(_ day: Int32)
    func focusSections() -> [SectionTabFfi]
    func invoke(_ id: String)
}

extension PostioSession: CalendarEngine {}

/// The controller chooses the view, the day and the ring, and lays the screen out; this holds the
/// last screen whole and hands back the width and clicks. No AppKit (#1264).
@MainActor
@Observable
public final class CalendarModel {
    public private(set) var screen: CalendarScreenFfi?
    public private(set) var sections: [SectionTabFfi]

    @ObservationIgnored private let engine: CalendarEngine
    @ObservationIgnored private var width: Double?

    public init(engine: CalendarEngine) {
        self.engine = engine
        sections = engine.focusSections()
    }

    public var isOpen: Bool { screen != nil }

    /// Whether the event was Calendar's, so nothing else need look at it.
    @discardableResult
    public func apply(_ event: UiEvent) -> Bool {
        switch event {
        case let .focusCalendar(next):
            screen = next
            return true
        case .focusSection:
            sections = engine.focusSections()
            return true
        case .focusCloseSurface(.calendar):
            screen = nil
            return true
        default:
            return false
        }
    }

    /// Only a change of a whole point is news: a live resize reports fractions many times a frame.
    public func laidOut(width next: Double) {
        let rounded = next.rounded()
        guard rounded > 0, rounded != width else { return }
        width = rounded
        engine.focusCalendarWidth(rounded)
    }

    public func pick(_ id: String) {
        guard screen != nil else { return }
        engine.focusCalendarPick(id)
    }

    /// A double click is the click's ring and then Return, as the keyboard would do it.
    public func open(_ id: String) {
        guard screen != nil else { return }
        engine.focusCalendarPick(id)
        engine.invoke("open_message")
    }

    public func pick(day: Int32) {
        guard screen != nil else { return }
        engine.focusCalendarPickDay(day)
    }

    public func run(_ command: String) {
        engine.invoke(command)
    }
}

import Foundation
import PostioFFI
import Testing

@testable import PostioKit

@MainActor
struct TodayModelTests {
    final class Engine: TodayEngine {
        var pointed: [UInt32] = []
        func focusTodayPoint(_ index: UInt32) { pointed.append(index) }
    }

    static let screen = TodayScreenFfi(
        title: "Today",
        parts: [
            TodayPartFfi(title: "Needs you", rows: [], empty: "Nothing is waiting on you."),
            TodayPartFfi(
                title: "Calendar",
                rows: [
                    TodayRowFfi(
                        index: 0, title: "Team offsite", detail: "All day", why: nil, cursor: true,
                        accessible: "Team offsite, All day")
                ],
                empty: "Nothing else today."),
        ],
        loaded: true,
        footer: [FocusHintFfi(key: "Return", label: "open"), FocusHintFfi(key: "e", label: "done")])

    @Test func todayOpensOnItsScreenAndClosesWithItsSurface() {
        let model = TodayModel(engine: Engine())
        #expect(!model.isOpen)
        #expect(model.apply(.focusToday(screen: Self.screen)))
        #expect(model.isOpen)
        #expect(model.screen?.parts.map(\.title) == ["Needs you", "Calendar"])
        #expect(!model.apply(.focusCloseSurface(kind: .calendar)), "another surface's close is not Today's")
        #expect(model.apply(.focusCloseSurface(kind: .today)))
        #expect(!model.isOpen)
    }

    @Test func pointingAtARowAsksTheControllerOnlyWhileTodayIsOpen() {
        let engine = Engine()
        let model = TodayModel(engine: engine)
        model.point(0)
        #expect(engine.pointed.isEmpty)
        model.apply(.focusToday(screen: Self.screen))
        model.point(0)
        #expect(engine.pointed == [0])
    }

    @Test func theFooterSpellsItsKeysAsTheOtherSurfacesDo() {
        let model = TodayModel(engine: Engine())
        model.apply(.focusToday(screen: Self.screen))
        #expect(model.footer.map(\.label) == ["open", "done"])
        #expect(model.footer.allSatisfy { !$0.cap.isEmpty })
    }
}

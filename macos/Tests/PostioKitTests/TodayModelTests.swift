import Foundation
import PostioFFI
import Testing

@testable import PostioKit

@MainActor
struct TodayModelTests {
    final class Engine: TodayEngine {
        var pointed: [UInt32] = []
        var invoked: [String] = []
        func focusTodayPoint(_ index: UInt32) { pointed.append(index) }
        func invoke(_ id: String) { invoked.append(id) }
    }

    static let screen = TodayScreenFfi(
        title: "Today",
        parts: [
            TodayPartFfi(title: "Needs you", note: "", rows: [], empty: "Nothing is waiting on you."),
            TodayPartFfi(
                title: "Calendar",
                note: "",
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

    static func row(_ index: UInt32, _ title: String, _ detail: String) -> TodayRowFfi {
        TodayRowFfi(
            index: index, title: title, detail: detail, why: nil, cursor: false,
            accessible: "\(title), \(detail)")
    }

    static func drawn(_ parts: [TodayPartFfi], loaded: Bool = true) -> [TodayScreen.Line] {
        TodayScreen.lines(of: TodayScreenFfi(title: "Today", parts: parts, loaded: loaded, footer: []))
    }

    @Test func theBriefDrawsItsSinceLineBetweenItsHeadingAndItsRows() {
        let line = Self.row(0, "Launch \u{b7} Grace: It moves to May.", "Decided")
        let brief = TodayPartFfi(
            title: "Catch me up", note: "Since Thu: 1 decided", rows: [line], empty: "")
        #expect(
            Self.drawn([brief]) == [
                .heading("Catch me up"), .note("Since Thu: 1 decided"), .row(line),
            ])
    }

    @Test func aBillIsARowUnderItsHeadingWithNoLineOfItsOwn() {
        let bill = Self.row(0, "power.example.test", "Due Fri 12 Dec")
        let part = TodayPartFfi(title: "Bills due", note: "", rows: [bill], empty: "")
        #expect(Self.drawn([part]) == [.heading("Bills due"), .row(bill)])
    }

    @Test func aFollowUpIsARowUnderItsHeading() {
        let wait = Self.row(0, "Can you confirm the venue?", "to Tamsin Okafor \u{b7} sent 4 days ago")
        let part = TodayPartFfi(title: "Follow-ups", note: "", rows: [wait], empty: "")
        #expect(Self.drawn([part]) == [.heading("Follow-ups"), .row(wait)])
    }

    @Test func aPartTheControllerLeavesOutDrawsNothingAndTheRestKeepTheirOrder() {
        let event = Self.row(0, "Flight to Lisbon", "Sat 09:40")
        let wait = Self.row(1, "Venue", "to Grace")
        let lines = Self.drawn([
            TodayPartFfi(title: "Coming up", note: "", rows: [event], empty: ""),
            TodayPartFfi(title: "Follow-ups", note: "", rows: [wait], empty: ""),
        ])
        #expect(lines == [.heading("Coming up"), .row(event), .heading("Follow-ups"), .row(wait)])
    }

    @Test func anEmptyPartSaysItsSentenceOnlyOnceTodayHasBeenRead() {
        let needs = TodayPartFfi(
            title: "Needs you", note: "", rows: [], empty: "Nothing is waiting on you.")
        #expect(Self.drawn([needs], loaded: false) == [.heading("Needs you")])
        #expect(
            Self.drawn([needs]) == [.heading("Needs you"), .empty("Nothing is waiting on you.")])
    }

    @Test func aRowThatTakesAnothersPlaceIsADifferentLine() {
        let before = Self.row(0, "Harbor API draft v3", "To-do")
        let after = Self.row(0, "Harbor API draft v3 \u{b7} Juno: It asks you.", "Asked of you")
        #expect(TodayScreen.Line.row(before) != TodayScreen.Line.row(after))
        #expect(Set(Self.drawn([Self.screen.parts[1]])).count == 2, "each line is its own identity")
    }

    @Test func rowIdentityStaysStableWhenCursorOrWhyChanges() {
        let plain = TodayRowFfi(
            index: 0, title: "Slides", detail: "Question \u{b7} Quinn", why: nil, cursor: false,
            accessible: "Slides, Question \u{b7} Quinn")
        let focused = TodayRowFfi(
            index: 0, title: "Slides", detail: "Question \u{b7} Quinn", why: "Asks for slides",
            cursor: true, accessible: "Slides, Asks for slides")
        #expect(TodayScreen.Line.row(plain).id == TodayScreen.Line.row(focused).id)
        #expect(TodayScreen.Line.row(focused).id == .row(0))
        #expect(TodayScreen.cursor(in: Self.screen) == 0)
    }

    @Test func openingARowPointsAndInvokesOpenMessageOnlyWhileTodayIsOpen() {
        let engine = Engine()
        let model = TodayModel(engine: engine)
        model.open(0)
        #expect(engine.pointed.isEmpty)
        #expect(engine.invoked.isEmpty)
        model.apply(.focusToday(screen: Self.screen))
        model.open(0)
        #expect(engine.pointed == [0])
        #expect(engine.invoked == ["open_message"])
    }
}

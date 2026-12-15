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

    static let emptyHeader = TodayHeaderFfi(dateLine: "Thursday, 10 December", summary: "", glance: [])

    static let screen = TodayScreenFfi(
        title: "Today",
        header: Self.emptyHeader,
        parts: [
            TodayPartFfi(
                kind: .needsYou, column: .secondary, title: "Needs you", subtitle: "", note: "",
                rows: [], empty: "Nothing is waiting on you."),
            TodayPartFfi(
                kind: .calendar, column: .primary, title: "Calendar", subtitle: "1 event", note: "",
                rows: [
                    TodayRowFfi(
                        index: 0, title: "Team offsite", detail: "All day", why: nil, cursor: true,
                        accessible: "Team offsite, All day", badge: nil, meta: "All day",
                        accentColor: "#2563eb", progress: nil)
                ],
                empty: "Nothing else today."),
        ],
        loaded: true,
        footer: [FocusHintFfi(key: "Return", label: "open"), FocusHintFfi(key: "e", label: "done")])

    @Test func theDateAndOverviewLeaveSpaceForTheCurrentRow() {
        var header = Self.emptyHeader
        header.summary = "Standup tomorrow at 9:30 AM"
        header.glance = [
            TodayGlanceChipFfi(kind: .calendar, label: "Tomorrow’s agenda", tone: .accent),
            TodayGlanceChipFfi(kind: .flight, label: "1 flight", tone: .accent),
            TodayGlanceChipFfi(kind: .package, label: "2 packages · 1 out today", tone: .success),
            TodayGlanceChipFfi(kind: .bill, label: "1 bill · $142.50", tone: .neutral),
            TodayGlanceChipFfi(kind: .needsYou, label: "8 need reply", tone: .accent),
            TodayGlanceChipFfi(kind: .followUp, label: "2 awaiting reply", tone: .neutral),
        ]
        let overview = TodayHeader(header: header)
        let compact = measured(overview, width: 800)
        #expect(compact.width <= 800)
        #expect(compact.height <= 100)
        header.summary = String(repeating: "Tomorrow morning ", count: 10)
        let long = measured(TodayHeader(header: header), width: 800)
        #expect(long.width <= 800 && long.height > compact.height)
    }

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

    static func row(
        _ index: UInt32, _ title: String, _ detail: String, badge: TodayBadgeFfi? = nil,
        meta: String = "", progress: UInt8? = nil
    ) -> TodayRowFfi {
        TodayRowFfi(
            index: index, title: title, detail: detail, why: nil, cursor: false,
            accessible: "\(title), \(detail)", badge: badge, meta: meta, accentColor: nil,
            progress: progress)
    }

    static func part(
        _ kind: TodayPartKindFfi, _ column: TodayColumnFfi, _ title: String, note: String = "",
        rows: [TodayRowFfi] = [], empty: String = ""
    ) -> TodayPartFfi {
        TodayPartFfi(
            kind: kind, column: column, title: title, subtitle: "", note: note, rows: rows,
            empty: empty)
    }

    static func drawn(_ parts: [TodayPartFfi], loaded: Bool = true) -> [TodayScreen.Line] {
        TodayScreen.lines(
            of: TodayScreenFfi(
                title: "Today", header: Self.emptyHeader, parts: parts, loaded: loaded, footer: []))
    }

    @Test func theBriefDrawsItsSinceLineBetweenItsHeadingAndItsRows() {
        let line = Self.row(0, "Launch \u{b7} Grace: It moves to May.", "Decided")
        let brief = Self.part(
            .catchUp, .secondary, "Catch me up", note: "Since Thu: 1 decided", rows: [line])
        #expect(
            Self.drawn([brief]) == [
                .heading("Catch me up"), .note("Since Thu: 1 decided"), .row(line),
            ])
    }

    @Test func aBillIsARowUnderItsHeadingWithNoLineOfItsOwn() {
        let bill = Self.row(0, "Lantern Power", "Due Fri 12 Dec", meta: "$142.50")
        let part = Self.part(.billsDue, .primary, "Bills due", rows: [bill])
        #expect(Self.drawn([part]) == [.heading("Bills due"), .row(bill)])
    }

    @Test func aFollowUpIsARowUnderItsHeading() {
        let wait = Self.row(0, "Can you confirm the venue?", "to Tamsin Okafor \u{b7} sent 4 days ago")
        let part = Self.part(.followUps, .secondary, "Follow-ups", rows: [wait])
        #expect(Self.drawn([part]) == [.heading("Follow-ups"), .row(wait)])
    }

    @Test func aPartTheControllerLeavesOutDrawsNothingAndTheRestKeepTheirOrder() {
        let event = Self.row(0, "Flight to Lisbon", "Sat 09:40")
        let wait = Self.row(1, "Venue", "to Grace")
        let lines = Self.drawn([
            Self.part(.comingUp, .primary, "Coming up", rows: [event]),
            Self.part(.followUps, .secondary, "Follow-ups", rows: [wait]),
        ])
        #expect(lines == [.heading("Coming up"), .row(event), .heading("Follow-ups"), .row(wait)])
    }

    @Test func anEmptyPartSaysItsSentenceOnlyOnceTodayHasBeenRead() {
        let needs = Self.part(
            .needsYou, .secondary, "Needs you", empty: "Nothing is waiting on you.")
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
            accessible: "Slides, Question \u{b7} Quinn", badge: nil, meta: "", accentColor: nil,
            progress: nil)
        let focused = TodayRowFfi(
            index: 0, title: "Slides", detail: "Question \u{b7} Quinn", why: "Asks for slides",
            cursor: true, accessible: "Slides, Asks for slides", badge: nil, meta: "",
            accentColor: nil, progress: nil)
        #expect(TodayScreen.Line.row(plain).id == TodayScreen.Line.row(focused).id)
        #expect(TodayScreen.Line.row(focused).id == .row(0))
        #expect(TodayScreen.cursor(in: Self.screen) == 0)
    }

    @Test func twoColumnSplitSeparatesLogisticsAndMailWithoutReordering() {
        let split = TodayScreen.columns(of: Self.screen)
        #expect(split.primary.map(\.kind) == [.calendar])
        #expect(split.secondary.map(\.kind) == [.needsYou])
    }

    @Test func displayDetailTrimsBadgePrefixWithoutMutatingRawDetail() {
        let pkg = Self.row(
            0, "Harbor Goods", "Out for delivery \u{b7} Arriving today by 6:00 PM",
            badge: TodayBadgeFfi(label: "Out for delivery", tone: .success), progress: 3)
        #expect(TodayScreen.displayDetail(for: pkg) == "Arriving today by 6:00 PM")
        let brief = Self.row(
            1, "Launch", "Decided", badge: TodayBadgeFfi(label: "Decided", tone: .success))
        #expect(TodayScreen.displayDetail(for: brief).isEmpty)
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

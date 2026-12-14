import PostioFFI
import Testing

@testable import PostioKit

@Suite struct FocusRowModelTests {
    static let keymap: [String: String] = [
        "reply": "e",
        "accept_invite": "y",
        "decline_invite": "Y",
        "snooze": "s",
        "capture_task": "t",
    ]

    static func binding(_ command: String) -> String? { keymap[command] }

    static func row(
        kind: FocusRowKindFfi = .conversation,
        id: Int64 = 1,
        unread: Bool = false,
        heading: String = "Today · Saturday 26 September",
        time: String = "15:51",
        pills: [LabelPillFfi] = [],
        marker: MarkerLineFfi? = nil,
        blockedBadge: String? = nil,
        validationCode: String? = nil
    ) -> FocusRowFfi {
        FocusRowFfi(
            kind: kind,
            id: id,
            thread: kind == .digest ? nil : id,
            threads: kind == .digest ? [] : [id],
            sender: "Ada Moreno", fromAddress: "ada@example.org",
            subject: "Re: Atlas Q3 budget, final numbers",
            preview: "Hi, the final Q3 numbers are in the attached sheet.",
            time: time,
            dayHeading: heading,
            unread: unread,
            countBadge: nil,
            blockedBadge: blockedBadge,
            hasAttachments: false,
            sendState: nil,
            pills: pills,
            marker: marker,
            writes: false, threadRow: nil, child: nil,
            validationCode: validationCode, copyCodeLabel: "Copy code", codeLabel: "Code"
        )
    }

    static let question = MarkerLineFfi(
            chip: "Question", spoken: "Question", automated: false,
        date: nil,
        quote: "Can you approve these by Friday so finance can close the quarter?",
        status: nil,
        note: nil, actions: [FocusRowActionFfi(command: "reply", label: "Reply")]
    )

    @Test func aConversationWithNoMarkerIsOneLine() {
        let model = FocusRowModel(Self.row(), binding: Self.binding)
        #expect(model.layout == .oneLine)
    }

    @Test func aMarkerGrowsTheSecondLine() {
        let model = FocusRowModel(Self.row(marker: Self.question), binding: Self.binding)
        #expect(model.layout == .twoLine)
        #expect(model.marker?.chip == "Question")
    }

    @Test func aReminderWithItsMarkerIsTwoLinesLikeAConversation() {
        let marker = MarkerLineFfi(
            chip: "No reply", spoken: "No reply", automated: false, date: "since Sat 26 Sep", quote: nil, status: nil,
            note: nil, actions: [FocusRowActionFfi(command: "reply", label: "Reply")])
        let model = FocusRowModel(Self.row(kind: .reminder, marker: marker), binding: Self.binding)
        #expect(model.layout == .twoLine)
    }

    @Test func aDigestIsItsOwnLayout() {
        let model = FocusRowModel(Self.row(kind: .digest), binding: Self.binding)
        #expect(model.layout == .digest)
    }

    @Test func aCodeIsShownAndCopiedFromTheRow() {
        let model = FocusRowModel(Self.row(validationCode: "483920"), binding: Self.binding)
        #expect(model.validationCode == "483920")
        #expect(model.copyCodeLabel == "Copy code")
        #expect(model.codeLabel == "Code")
        #expect(model.showsCode)
        #expect(model.codeLine == "Code: 483920")
        #expect(model.accessibilityLabel.contains("Code: 483920"))
    }

    @Test func noCodeKeepsTheCopyWordsButShowsNothing() {
        let model = FocusRowModel(Self.row(), binding: Self.binding)
        #expect(model.validationCode == nil)
        #expect(model.copyCodeLabel == "Copy code")
        #expect(!model.showsCode)
        #expect(!model.accessibilityLabel.contains("Code:"))
    }

    @Test func eachLayoutHasAFixedHeightSoNothingIsMeasured() {
        #expect(FocusRowMetrics.height(.oneLine, headed: false) == 40)
        #expect(FocusRowMetrics.height(.digest, headed: false) == 40)
        #expect(FocusRowMetrics.height(.twoLine, headed: false) == 72)
        #expect(FocusRowMetrics.height(.oneLine, headed: true) == 72)
        #expect(FocusRowMetrics.height(.twoLine, headed: true) == 104)
    }

    @Test func atMostTwoPillsReachTheLine() {
        let pills = [
            LabelPillFfi(name: "Atlas", color: "#d9822b"),
            LabelPillFfi(name: "Home", color: nil),
            LabelPillFfi(name: "Kids", color: "#c23030"),
        ]
        let model = FocusRowModel(Self.row(pills: pills), binding: Self.binding)
        #expect(model.pills.map(\.name) == ["Atlas", "Home"])
    }

    @Test func aPillKeepsTheColourItsLabelWasGivenAndOneOfItsOwnWhenItHasNone() {
        let pills = [
            LabelPillFfi(name: "Atlas", color: "#ff8000"),
            LabelPillFfi(name: "Home", color: nil),
            LabelPillFfi(name: "Kids", color: nil),
        ]
        let model = FocusRowModel(Self.row(pills: pills), binding: Self.binding)
        #expect(model.pills[0].colour == LabelColour(red: 1, green: 128.0 / 255, blue: 0))
        let home = LabelColour.of(name: "Home", stored: nil)
        #expect(home != nil)
        #expect(model.pills[1].colour == home)
        #expect(LabelColour.of(name: "Home", stored: nil) == LabelColour.of(name: " home ", stored: nil))
        #expect(LabelColour.of(name: "Kids", stored: "#ff8000") == model.pills[0].colour)
        #expect(LabelColour(hex: "orange") == nil)
        #expect(LabelColour(hex: "#12345") == nil)
    }

    @Test func anActionsKeycapIsTheUsersBindingNotALiteral() {
        let model = FocusRowModel(Self.row(marker: Self.question), binding: Self.binding)
        #expect(model.marker?.actions.map(\.label) == ["Reply"])
        #expect(model.marker?.actions.map(\.cap) == ["e"])

        let rebound = FocusRowModel(Self.row(marker: Self.question)) { command in
            command == "reply" ? "r" : nil
        }
        #expect(rebound.marker?.actions.map(\.cap) == ["r"])
    }

    @Test func anActionWithNoKeyDrawsNoCap() {
        let model = FocusRowModel(Self.row(marker: Self.question)) { _ in nil }
        #expect(model.marker?.actions.first?.cap == .some(nil))
    }

    @Test func anInvitesTwoAnswersKeepTheirOwnKeys() {
        let invite = MarkerLineFfi(
            chip: "Invite", spoken: "Invite", automated: false, date: "Tue 29 Sep · 10:00–10:45", quote: nil, status: nil,
            note: nil, actions: [
                FocusRowActionFfi(command: "accept_invite", label: "Accept"),
                FocusRowActionFfi(command: "decline_invite", label: "Decline"),
            ])
        let model = FocusRowModel(Self.row(marker: invite), binding: Self.binding)
        #expect(model.marker?.actions.map(\.cap) == ["y", "⇧Y"])
    }

    @Test func aCapIsSpelledAsTheKeymapSpellsItWithGlyphsForChords() {
        #expect(KeyCapSpelling.cap("e") == "e")
        #expect(KeyCapSpelling.cap("Y") == "⇧Y")
        #expect(KeyCapSpelling.cap("X") == "⇧X")
        #expect(KeyCapSpelling.cap("!") == "!")
        #expect(KeyCapSpelling.cap("g o") == "g o")
        #expect(KeyCapSpelling.cap("cmd+k") == "⌘K")
        #expect(KeyCapSpelling.cap("j/k") == "j k")
        #expect(KeyCapSpelling.cap("]/[") == "] [")
        #expect(KeyCapSpelling.cap("J/K") == "⇧J ⇧K")
        #expect(KeyCapSpelling.cap("alt+Left/alt+Right") == "⌥← ⌥→")
        #expect(KeyCapSpelling.cap("Up Down") == "↑↓")
        #expect(KeyCapSpelling.cap("Up/Down/Left/Right") == "↑↓←→")
        #expect(KeyCapSpelling.cap("cmd+1\u{2013}3") == "⌘1\u{2013}3")
        #expect(KeyCapSpelling.cap("alt+1\u{2013}4") == "⌥1\u{2013}4")
        #expect(KeyCapSpelling.cap("1\u{2013}4") == "1\u{2013}4")
        #expect(KeyCapSpelling.cap("/") == "/")
        #expect(KeyCapSpelling.cap(nil) == nil)
        // Escape and Tab are words on a cap; the menu's glyphs are unreadable at a cap's 10 pt. A
        // chord keeps the glyphs.
        #expect(KeyCapSpelling.cap("Escape") == "Esc")
        #expect(KeyCapSpelling.cap("Tab") == "Tab")
        #expect(KeyCapSpelling.cap("shift+Tab") == "⇧⇥")
    }

    @Test func theQuoteIsDrawnVerbatimInsideQuotationMarks() {
        let model = FocusRowModel(Self.row(marker: Self.question), binding: Self.binding)
        #expect(
            model.marker?.quoted
                == "\u{201c}Can you approve these by Friday so finance can close the quarter?\u{201d}"
        )
    }

    @Test func anInviteSaysWhatItClashesWithAndSaysItAloud() {
        let invite = MarkerLineFfi(
            chip: "Invite", spoken: "Invite", automated: false, date: "Tue 29 Sep · 10:00–10:45", quote: nil,
            status: nil, note: "Clashes with Standup",
            actions: [FocusRowActionFfi(command: "accept_invite", label: "Accept")])
        let model = FocusRowModel(Self.row(marker: invite), binding: Self.binding)
        #expect(model.marker?.note == "Clashes with Standup")
        #expect(model.accessibilityLabel.contains("Invite Tue 29 Sep · 10:00–10:45, Clashes with Standup"))
    }

    @Test func aStatusStandsWhereTheActionsWouldBe() {
        let answered = MarkerLineFfi(
            chip: "Invite", spoken: "Invite", automated: false, date: "Tue 29 Sep · 10:00–10:45", quote: nil, status: "Accepted",
            note: nil, actions: [])
        let model = FocusRowModel(Self.row(marker: answered), binding: Self.binding)
        #expect(model.marker?.status == "Accepted")
        #expect(model.marker?.actions.isEmpty == true)
    }

    @Test func anAutomatedSendersTodoIsHeardAsAutomatedAndKeepsTheFlagForTheInk() {
        let notice = MarkerLineFfi(
            chip: "To-do", spoken: "To-do from an automated sender", automated: true,
            date: "Fri 2 Oct", quote: "Send the weir readings.", status: nil, note: nil, actions: [])
        let model = FocusRowModel(Self.row(marker: notice), binding: Self.binding)
        #expect(model.marker?.automated == true)
        #expect(model.accessibilityLabel.contains("To-do from an automated sender Fri 2 Oct"))
        #expect(!model.accessibilityLabel.contains(", To-do Fri"))
    }

    @Test func aBlockedSendersRowWearsTheBlockedWordAndNoOtherRowDoes() {
        let blocked = FocusRowModel(Self.row(blockedBadge: "blocked"), binding: Self.binding)
        #expect(blocked.blockedBadge == "blocked")
        #expect(blocked.accessibilityLabel.contains("blocked"))
        #expect(FocusRowModel(Self.row(), binding: Self.binding).blockedBadge == nil)
    }

    @Test func unreadIsBold() {
        #expect(FocusRowModel(Self.row(unread: true), binding: Self.binding).bold)
        #expect(!FocusRowModel(Self.row(unread: false), binding: Self.binding).bold)
    }

    @Test func theDotIsUnreadNotAnAction() {
        let dot = { (unread: Bool, marker: MarkerLineFfi?) in
            FocusRowModel(Self.row(unread: unread, marker: marker), binding: Self.binding).dot
        }
        #expect(dot(true, nil))
        #expect(dot(true, Self.question))
        #expect(!dot(false, Self.question))
        #expect(!dot(false, nil))
        #expect(
            !FocusRowModel(Self.row(kind: .digest, unread: true), binding: Self.binding).dot)
    }

    @Test func aScreenReaderHearsTheRowAndItsMarker() {
        let model = FocusRowModel(
            Self.row(unread: true, marker: Self.question), binding: Self.binding)
        #expect(
            model.accessibilityLabel
                == "Ada Moreno, Re: Atlas Q3 budget, final numbers, "
                + "Hi, the final Q3 numbers are in the attached sheet., unread, "
                + "Question: \u{201c}Can you approve these by Friday so finance can close the quarter?\u{201d}"
        )
    }
}

@MainActor
@Suite struct FocusListModelTests {
    final class Rows: FocusRowSource {
        var rows: [FocusRowFfi?]
        var asked: [UInt32] = []
        var probes = 0
        init(_ rows: [FocusRowFfi?]) { self.rows = rows }
        var focusRowCount: UInt32 { UInt32(rows.count) }
        var residentFocusPositions: [UInt32] {
            rows.indices.compactMap { rows[$0] == nil ? nil : UInt32($0) }
        }
        func residentFocusRow(at position: UInt32) -> FocusRowFfi? {
            probes += 1
            return Int(position) < rows.count ? rows[Int(position)] : nil
        }
        func focusRow(at position: UInt32) -> FocusRowFfi? {
            asked.append(position)
            return Int(position) < rows.count ? rows[Int(position)] : nil
        }
    }

    static let today = "Today · Saturday 26 September"
    static let yesterday = "Yesterday · Friday 25 September"

    static func row(
        _ id: Int64, _ heading: String, time: String = "15:51", marker: MarkerLineFfi? = nil
    ) -> FocusRowFfi {
        FocusRowModelTests.row(id: id, heading: heading, time: time, marker: marker)
    }

    static func list(_ rows: [FocusRowFfi?]) -> (FocusListModel, Rows) {
        let source = Rows(rows)
        let model = FocusListModel(source: source, binding: FocusRowModelTests.binding)
        model.reset(total: source.focusRowCount)
        return (model, source)
    }

    @Test func aRefreshOnlyRechecksResidentRowsAfterALongScroll() {
        let marked = Self.row(1, Self.today, marker: FocusRowModelTests.question)
        let (model, source) = Self.list(Array(repeating: marked, count: 10_000))
        for page in 0..<source.focusRowCount / FocusListModel.pageSize {
            _ = model.pageArrived(page)
        }
        source.rows = Array(repeating: nil, count: 10_000)
        source.asked.removeAll()
        source.probes = 0
        model.reset(total: source.focusRowCount)
        #expect(source.probes == 0)
        #expect(model.height(at: 51) == FocusRowMetrics.height(.twoLine, headed: false))

        source.rows[49] = Self.row(2, Self.yesterday)
        source.rows[50] = Self.row(3, Self.today)
        model.reset(total: source.focusRowCount)
        #expect(source.probes == 2)
        #expect(source.asked.isEmpty)
        #expect(model.height(at: 50) == FocusRowMetrics.height(.oneLine, headed: true))
        model.reset(total: 50)
        model.reset(total: 10_000)
        #expect(model.height(at: 51) == FocusRowMetrics.height(.oneLine, headed: false))
    }

    @Test func theCountIsTheEnginesNotAnArrayHeldHere() {
        let (model, _) = Self.list([Self.row(1, Self.today), Self.row(2, Self.today)])
        #expect(model.count == 2)
        model.reset(total: 7)
        #expect(model.count == 7)
    }

    @Test func aDayHeadingIsDrawnOverTheFirstRowOfEachDayOnly() {
        let (model, _) = Self.list([
            Self.row(1, Self.today),
            Self.row(2, Self.today),
            Self.row(3, Self.yesterday),
            Self.row(4, Self.yesterday),
        ])
        #expect((0..<4).map { model.row(at: $0)?.heading } == [Self.today, nil, Self.yesterday, nil])
    }

    @Test func aZoneChangeDrawsTheRowsTimeAgainInTheNewZone() {
        let (model, source) = Self.list([
            Self.row(1, Self.today, time: "23:49"), Self.row(2, Self.today, time: "23:12"),
        ])
        #expect(model.row(at: 0)?.time == "23:49")
        #expect(model.row(at: 1)?.heading == nil, "the second row is the same day")

        // Five hours west, the older row falls into the day before, so the heading moves with it.
        source.rows = [
            Self.row(1, Self.today, time: "16:49"), Self.row(2, Self.yesterday, time: "16:12"),
        ]
        model.timesChanged()

        #expect(model.row(at: 0)?.time == "16:49")
        #expect(model.row(at: 1)?.time == "16:12")
        #expect(model.row(at: 0)?.heading == Self.today)
        #expect(
            model.row(at: 1)?.heading == Self.yesterday,
            "the second row starts a day now, and a day it was learned under is not the day it is")
        #expect(
            model.height(at: 1) == FocusRowMetrics.height(.oneLine, headed: true),
            "so it is a headed row's height too")
    }

    @Test func aRowWhosePageHasNotArrivedIsAPlaceholder() {
        let (model, _) = Self.list([Self.row(1, Self.today), nil])
        #expect(model.row(at: 1) == nil)
        #expect(model.row(at: 5) == nil)
    }

    @Test func aHeightIsAnsweredWithoutAskingTheEngine() {
        // `heightOfRow` is asked for every row; it must never reach the FFI, or a 10k-row inbox
        // fetches every page.
        let (model, source) = Self.list([Self.row(1, Self.today), Self.row(2, Self.today)])
        source.asked = []
        _ = (0..<2).map { model.height(at: $0) }
        #expect(source.asked.isEmpty)
        #expect(model.height(at: 0) == FocusRowMetrics.height(.oneLine, headed: true))
        #expect(model.height(at: 1) == FocusRowMetrics.height(.oneLine, headed: false))
    }

    @Test func aPageArrivingLearnsItsRowsShapesAndSaysWhichToRedraw() {
        let marked = FocusRowModelTests.question
        let (model, _) = Self.list([
            Self.row(1, Self.today),
            Self.row(2, Self.today, marker: marked),
            Self.row(3, Self.yesterday),
        ])
        let changed = model.pageArrived(0)
        #expect(changed.contains(integersIn: 0..<3))
        #expect(model.height(at: 0) == FocusRowMetrics.height(.oneLine, headed: true))
        #expect(model.height(at: 1) == FocusRowMetrics.height(.twoLine, headed: false))
        #expect(model.height(at: 2) == FocusRowMetrics.height(.oneLine, headed: true))
    }

    @Test func aPageArrivingAfterTheNextOneRedrawsTheNextPagesFirstRow() {
        // Rows 50 and 49 straddle a page boundary: whether 50 starts a day is only known once 49
        // is.
        let size = Int(FocusListModel.pageSize)
        var rows: [FocusRowFfi?] = Array(repeating: nil, count: size)
        rows.append(Self.row(51, Self.today))
        let (model, source) = Self.list(rows)
        _ = model.pageArrived(1)
        #expect(model.row(at: size)?.heading == nil)

        source.rows = (0..<size).map { Self.row(Int64($0 + 1), Self.today) } + [Self.row(51, Self.today)]
        let changed = model.pageArrived(0)
        #expect(changed.contains(size))
        #expect(model.row(at: size)?.heading == nil)

        source.rows[size - 1] = Self.row(50, Self.yesterday)
        _ = model.pageArrived(0)
        #expect(model.row(at: size)?.heading == Self.today)
    }

    @Test func theListOpensWithTheCursorOnItsFirstRow() {
        let (model, _) = Self.list([Self.row(1, Self.today), Self.row(2, Self.today)])
        #expect(model.cursor == 0)
        model.reset(total: 0)
        #expect(model.cursor == nil)
        model.reset(total: 3)
        #expect(model.cursor == 0)
    }

    @Test func aListChangingForgetsWhatItLearned() {
        let (model, source) = Self.list([Self.row(1, Self.today, marker: FocusRowModelTests.question)])
        _ = model.pageArrived(0)
        #expect(model.height(at: 0) == FocusRowMetrics.height(.twoLine, headed: true))
        source.rows = [Self.row(9, Self.today)]
        model.reset(total: 1)
        #expect(model.height(at: 0) == FocusRowMetrics.height(.oneLine, headed: true))
    }

    @Test func aKeyRetunedIsAskedForAgain() {
        var keys = ["reply": "e"]
        let source = Rows([Self.row(1, Self.today, marker: FocusRowModelTests.question)])
        let model = FocusListModel(source: source) { keys[$0] }
        model.reset(total: 1)
        #expect(model.row(at: 0)?.marker?.actions.first?.cap == "e")
        keys["reply"] = "r"
        // Cached until the keymap changes: a binding lookup clones the keymap on the other side.
        #expect(model.row(at: 0)?.marker?.actions.first?.cap == "e")
        model.keymapChanged()
        #expect(model.row(at: 0)?.marker?.actions.first?.cap == "r")
    }
}

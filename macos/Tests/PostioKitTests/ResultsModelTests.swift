import Foundation
import PostioFFI
import Testing

@testable import PostioKit

@MainActor
struct ResultsModelTests {
    final class Engine: ResultsEngine {
        var reads: [UInt64] = []
        var pointed: [UInt64] = []
        var opened: [UInt64] = []
        var invoked: [String] = []
        var pending: Set<UInt64> = []

        func focusSearchRow(_ position: UInt64) -> ResultRowFfi? {
            reads.append(position)
            return pending.contains(position) ? nil : ResultsModelTests.row(position)
        }
        func focusSearchFile(_ position: UInt64) -> FileCardFfi? {
            fileReads.append(position)
            return position < 3 ? ResultsModelTests.card(position) : nil
        }
        var fileReads: [UInt64] = []
        func focusSearchPerson(_ position: UInt64) -> PersonRowFfi? {
            personReads.append(position)
            return position < 2 ? ResultsModelTests.person(position) : nil
        }
        var personReads: [UInt64] = []
        func focusSearchEvent(_ position: UInt64) -> EventRowFfi? {
            eventReads.append(position)
            return position < 2
                ? EventRowFfi(
                    when: "Thu 1 Oct, 12:30", title: position == 0 ? "Lunch with Ana" : "Offsite prep",
                    location: "Harbor Café", calendarName: "Personal", colour: "#c8742a", focused: position == 0,
                    accessible: "Lunch with Ana, Thu 1 Oct, 12:30, Personal")
                : nil
        }
        var eventReads: [UInt64] = []
        func focusSearchPoint(_ position: UInt64) { pointed.append(position) }
        func focusSearchOpen(_ position: UInt64) { opened.append(position) }
        func focusSearchTab(_ tab: ResultsTabFfi) {}
        func focusSearchOrder(_ order: ConversationOrderFfi) {}
        func invoke(_ id: String) { invoked.append(id) }
    }

    nonisolated static func row(_ position: UInt64) -> ResultRowFfi {
        ResultRowFfi(
            id: Int64(position) + 100, thread: nil, group: 0, topHit: position < 3, sender: "Ada Moreno", fromAddress: "ada@example.org",
            unread: false, reason: nil, subject: [RunFfi(text: "Atlas", highlighted: true, style: .plain)],
            pills: [], attachments: false, countBadge: nil, summary: nil, sourceTag: "body", sourceIsFile: false,
            passage: [], folder: "in:Inbox", date: "26 Sep", checked: false, accessible: "Ada Moreno")
    }

    static func group(_ title: String, first: UInt64, rows: UInt64, topHits: Bool = false) -> ResultGroupFfi {
        ResultGroupFfi(
            title: title, count: String(rows), note: nil, first: first, rows: rows, topHits: topHits,
            accessible: "\(title) · \(rows)")
    }

    static func results(cursor: UInt64? = 0) -> UiEvent {
        .focusResults(
            view: ResultsViewFfi(
                tabs: [TabFfi(tab: .conversations, label: "Threads", count: "26", selected: true, key: "cmd+1")],
                order: .bestMatch, sortable: true, countLine: "26 threads", subLine: "12 files · 6 people · last 12 months",
                months: [], timelineHint: "Matches by month · drag across months to narrow", timelineStep: nil,
                groups: [
                    group("Top hits", first: 0, rows: 3, topHits: true),
                    group("September 2026", first: 3, rows: 9),
                    group("August 2026", first: 12, rows: 14),
                ],
                rows: 26, cursor: cursor, footerHints: [], footerRight: "26 threads · local index · 41 ms",
                selected: 0, bulk: [], selectAll: nil, files: nil))
    }

    nonisolated static func card(_ position: UInt64) -> FileCardFfi {
        FileCardFfi(
            attachment: Int64(position) + 70, message: Int64(position) + 1000, kind: "PDF", preview: .page,
            marked: nil, name: [RunFfi(text: "notes.pdf", highlighted: false, style: .plain)], meta: "", line: [],
            subject: "in ‘Notes’", focused: false, accessible: "notes.pdf")
    }

    static func files(cursor: UInt64? = 0) -> UiEvent {
        .focusResults(
            view: ResultsViewFfi(
                tabs: [TabFfi(tab: .files, label: "Files", count: "3", selected: true, key: "cmd+2")],
                order: .newest, sortable: false, countLine: "26 threads", subLine: "3 files", months: [], timelineHint: "",
                timelineStep: nil, groups: [], rows: 3, cursor: cursor, footerHints: [], footerRight: "",
                selected: 0, bulk: [], selectAll: nil,
                files: FilesHeaderFfi(title: "Files whose name or contents match", note: "contents are indexed")))
    }

    nonisolated static func person(_ position: UInt64) -> PersonRowFfi {
        PersonRowFfi(
            address: position == 0 ? "ada@example.com" : "tomas@example.com",
            name: position == 0 ? "Ada Moreno" : "Tomás Reyes", initials: position == 0 ? "AM" : "TR",
            messages: "3 messages", last: "26 Sep", focused: position == 0,
            accessible: "Ada Moreno, ada@example.com, 3 messages, last 26 Sep")
    }

    static func people(cursor: UInt64? = 0) -> UiEvent {
        .focusResults(
            view: ResultsViewFfi(
                tabs: [
                    TabFfi(tab: .conversations, label: "Threads", count: "26", selected: false, key: "cmd+1"),
                    TabFfi(tab: .people, label: "People", count: "2", selected: true, key: "cmd+3"),
                ],
                order: .bestMatch, sortable: true, countLine: "26 threads", subLine: "2 people", months: [],
                timelineHint: "", timelineStep: nil, groups: [], rows: 2, cursor: cursor, footerHints: [],
                footerRight: "", selected: 0, bulk: [], selectAll: nil, files: nil))
    }

    static func events() -> UiEvent {
        .focusResults(
            view: ResultsViewFfi(
                tabs: [
                    TabFfi(tab: .conversations, label: "Threads", count: "26", selected: false, key: "cmd+1"),
                    TabFfi(tab: .events, label: "Events", count: "2", selected: true, key: "cmd+alt+4"),
                ],
                order: .bestMatch, sortable: true, countLine: "26 threads", subLine: "2 events", months: [],
                timelineHint: "", timelineStep: nil, groups: [], rows: 2, cursor: 0, footerHints: [],
                footerRight: "", selected: 0, bulk: [], selectAll: nil, files: nil))
    }

    @Test func theMatchSummaryHasItsOwnLineInsideAResult() {
        var row = Self.row(0)
        row.summary = "6 of 12 messages match"
        row.countBadge = "12"
        let size = measured(ResultRowView(row: row, selecting: false), width: 800)
        #expect(size.width <= 800)
        #expect(size.height >= 32)
        #expect(size.height <= ResultsModel.Metrics.row)
    }

    @Test func theEventsTabIsAListOfEventsThatOpenInCalendar() {
        let engine = Engine()
        let model = ResultsModel(engine: engine)
        model.apply(Self.results())
        #expect(!model.isEvents)
        #expect(model.apply(Self.events()) == .redraw)
        #expect(model.isEvents && !model.isPeople && !model.isFiles)
        #expect(model.count == 0, "the table draws nothing under the list")
        #expect(model.eventCount == 2)
        #expect(model.event(at: 1)?.title == "Offsite prep")
        #expect(model.event(at: 1)?.title == "Offsite prep")
        #expect(engine.eventReads == [1], "read once, then remembered")
        #expect(model.event(at: 2) == nil)
        model.point(event: 1)
        #expect(engine.pointed == [1])
        model.open(event: 0)
        #expect(engine.opened == [0], "↩ opens the event's day")
        model.apply(Self.results())
        #expect(!model.isEvents && model.eventCount == 0)
    }

    @Test func thePeopleTabIsAListOfPeopleNotTableRows() {
        let engine = Engine()
        let model = ResultsModel(engine: engine)
        model.apply(Self.results())
        #expect(!model.isPeople)
        #expect(model.apply(Self.people()) == .redraw)
        #expect(model.isPeople)
        #expect(!model.isFiles)
        #expect(model.count == 0, "the table draws nothing under the list")
        #expect(model.personCount == 2)
        #expect(model.person(at: 1)?.address == "tomas@example.com")
        #expect(model.person(at: 1)?.address == "tomas@example.com")
        #expect(engine.personReads == [1], "read once, then remembered")
        #expect(model.person(at: 2) == nil)
        model.point(person: 1)
        #expect(engine.pointed == [1])
        model.open(person: 0)
        #expect(engine.pointed == [1], "an activation points for itself")
        #expect(engine.opened == [0], "↩ runs from: them for that person")
        #expect(engine.invoked.isEmpty)
        model.apply(Self.results())
        #expect(!model.isPeople)
        #expect(model.personCount == 0)
    }

    @Test func theFilesTabIsAGridOfCardsNotTableRows() {
        let engine = Engine()
        let model = ResultsModel(engine: engine)
        model.apply(Self.results())
        #expect(!model.isFiles)
        #expect(model.sortable)
        #expect(model.apply(Self.files()) == .redraw)
        #expect(model.isFiles)
        #expect(model.order == .newest)
        #expect(!model.sortable)
        #expect(model.filesHeader?.title == "Files whose name or contents match")
        #expect(model.count == 0, "the table draws nothing under the grid")
        #expect(model.cardCount == 3)
        #expect(model.card(at: 1)?.attachment == 71)
        #expect(model.card(at: 1)?.attachment == 71)
        #expect(engine.fileReads == [1], "read once, then remembered")
        #expect(model.card(at: 3) == nil)
        model.apply(Self.files(cursor: 1))
        _ = model.card(at: 1)
        #expect(engine.fileReads == [1, 1])
        #expect(model.cursor == 1)
        model.open(card: 2)
        #expect(engine.opened == [2], "a double click names its card")
        #expect(engine.invoked.isEmpty)
        model.open(card: 3)
        #expect(engine.opened == [2], "and nothing past the last card")
    }

    @Test func groupHeadersPrecedeTheirRows() {
        let model = ResultsModel(engine: Engine())
        #expect(model.apply(Self.results()) == .open)

        #expect(model.count == 3 + 9 + 14 + 3)
        #expect(model.item(at: 0) == .header(0))
        #expect(model.item(at: 1) == .row(0))
        #expect(model.item(at: 3) == .row(2))
        #expect(model.item(at: 4) == .header(1))
        #expect(model.item(at: 5) == .row(3))
        #expect(model.item(at: 14) == .header(2))
        #expect(model.item(at: 15) == .row(12))
        #expect(model.item(at: 28) == .row(25))
        #expect(model.item(at: 29) == nil)
        #expect(model.tableRow(of: 12) == 15)
    }

    @Test func topHitsRowsAre66TallOthers58AndHeaders32() {
        let model = ResultsModel(engine: Engine())
        model.apply(Self.results())

        #expect(model.height(at: 0) == 32)
        #expect(model.height(at: 1) == 66)
        #expect(model.height(at: 3) == 66)
        #expect(model.height(at: 4) == 32)
        #expect(model.height(at: 5) == 58)
        #expect(model.height(at: 28) == 58)
    }

    @Test func aResultsPageRereadsOnlyItsRange() {
        let engine = Engine()
        let model = ResultsModel(engine: engine)
        model.apply(Self.results())
        for position in 0..<10 { _ = model.row(at: UInt64(position)) }
        engine.reads = []

        #expect(model.apply(.focusResultsPage(first: 2, count: 3)) == .rows(IndexSet([3, 5, 6])))
        for position in 0..<10 { _ = model.row(at: UInt64(position)) }

        #expect(engine.reads == [2, 3, 4])
    }

    @Test func aPendingRowIsAskedForAgainNotRemembered() {
        let engine = Engine()
        engine.pending = [5]
        let model = ResultsModel(engine: engine)
        model.apply(Self.results())

        #expect(model.row(at: 5) == nil)
        engine.pending = []
        #expect(model.row(at: 5)?.id == 105)
        #expect(engine.reads == [5, 5])
    }

    @Test func theCursorMovesWhereTheControllerSays() {
        let model = ResultsModel(engine: Engine())
        model.apply(Self.results(cursor: 0))

        #expect(model.apply(.focusResultsCursor(position: 4)) == .cursor(previous: 1))
        #expect(model.cursor == 4)
        #expect(model.cursorRow == 6)
    }

    @Test func aClickIsToldAndAHeaderIsNot() {
        let engine = Engine()
        let model = ResultsModel(engine: engine)
        model.apply(Self.results())

        model.point(tableRow: 4)
        model.point(tableRow: 5)
        model.open(tableRow: 6)

        #expect(engine.pointed == [3], "an activation points for itself")
        #expect(
            engine.opened == [4],
            "an activation names its row, so it opens that result whatever surface is up (#2313)")
        #expect(engine.invoked.isEmpty, "and the open command is not sent after it")
        #expect(model.cursor == 0, "the ring moves when the controller says, not here")
    }

    @Test func aNewFrameForgetsTheRowsReadAndLeavingCloses() {
        let engine = Engine()
        let model = ResultsModel(engine: engine)
        model.apply(Self.results())
        _ = model.row(at: 1)

        #expect(model.apply(Self.results()) == .redraw)
        _ = model.row(at: 1)
        #expect(engine.reads == [1, 1])

        #expect(model.apply(.focusLeaveResults) == .close)
        #expect(!model.isOpen)
        #expect(model.count == 0)
    }

    static func splice(focused: UInt32? = nil) -> UiEvent {
        .focusResultSplice(
            splice: ResultSpliceFfi(
                anchor: 0,
                children: [
                    .match(
                        message: 103, number: 3, tag: "message 3",
                        passage: [RunFfi(text: "rate-limit headers", highlighted: true, style: .plain)],
                        sender: "Tom\u{e1}s Reyes", initials: "TR", time: "Thu"),
                    .gap(text: "Message 4 doesn't match \u{b7} Ben, Thu"),
                    .match(message: 105, number: 5, tag: "message 5 \u{b7} file", passage: [],
                           sender: "You", initials: "Y", time: "Fri"),
                    .match(message: 106, number: 6, tag: "message 6", passage: [],
                           sender: "Ana Ruiz", initials: "AR", time: "Sat"),
                ],
                focused: focused))
    }

    @Test func aMatchLineIsReadWithWhoWroteItAndWhen() {
        let child = ResultChildFfi.match(
            message: 103, number: 3, tag: "message 3",
            passage: [RunFfi(text: "rate-limit headers", highlighted: true, style: .plain)],
            sender: "Tom\u{e1}s Reyes", initials: "TR", time: "Thu")
        #expect(
            ResultChildView.accessible(child)
                == "Tom\u{e1}s Reyes, message 3, rate-limit headers, Thu")
    }

    @Test func anOpenedResultsLinesAreDrawnAfterItsRowAndPushTheRestDown() {
        let model = ResultsModel(engine: Engine())
        model.apply(Self.results())
        let before = model.count

        #expect(model.apply(Self.splice()) == .spliced(removed: nil, inserted: 2..<6))
        #expect(model.count == before + 4)
        #expect(model.item(at: 1) == .row(0))
        #expect(model.item(at: 2) == .child(0))
        #expect(model.item(at: 5) == .child(3))
        #expect(model.item(at: 6) == .row(1), "the next result keeps its position, lower down")
        #expect(model.tableRow(of: 1) == 6)
        #expect(model.height(at: 2) == ResultsModel.Metrics.child)
        #expect(model.height(at: 3) == ResultsModel.Metrics.gap, "one 30-tall line")
        #expect(model.height(at: 6) == ResultsModel.Metrics.topHit)
        #expect(model.group(at: 4)?.title == "Top hits")
        if case let .gap(text)? = model.child(at: 1) {
            #expect(text.hasPrefix("Message 4 doesn't match"))
        } else {
            Issue.record("the second line is the gap")
        }
    }

    @Test func theRingMovesOntoAChildAndBackToItsRow() {
        let model = ResultsModel(engine: Engine())
        model.apply(Self.results(cursor: 0))
        model.apply(Self.splice())
        #expect(model.cursorRow == 1)

        #expect(model.apply(.focusResultChildFocus(child: 2)) == .cursor(previous: 1))
        #expect(model.cursorRow == 4, "the third line, not the result's own row")
        #expect(model.apply(.focusResultChildFocus(child: nil)) == .cursor(previous: 4))
        #expect(model.cursorRow == 1)
    }

    @Test func aFoldedResultTakesItsLinesBackAndAClickOnALineIsNotAResult() {
        let engine = Engine()
        let model = ResultsModel(engine: engine)
        model.apply(Self.results())
        let before = model.count
        model.apply(Self.splice())

        model.point(tableRow: 3)
        #expect(engine.pointed.isEmpty, "a line has no click of its own")
        #expect(model.apply(.focusResultSplice(splice: nil)) == .spliced(removed: 2..<6, inserted: nil))
        #expect(model.count == before)
        #expect(model.item(at: 2) == .row(1))
    }
}

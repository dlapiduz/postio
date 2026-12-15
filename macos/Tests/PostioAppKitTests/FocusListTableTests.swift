import AppKit
import PostioFFI
import SwiftUI
import Testing

@testable import PostioAppKit
@testable import PostioKit

@MainActor
struct FocusListTableTests {
    final class Rows: FocusRowSource {
        var rows: [FocusRowFfi?]
        init(_ rows: [FocusRowFfi?]) { self.rows = rows }
        var focusRowCount: UInt32 { UInt32(rows.count) }
        var residentFocusPositions: [UInt32] {
            rows.indices.compactMap { rows[$0] == nil ? nil : UInt32($0) }
        }
        func residentFocusRow(at position: UInt32) -> FocusRowFfi? {
            Int(position) < rows.count ? rows[Int(position)] : nil
        }
        func focusRow(at position: UInt32) -> FocusRowFfi? {
            Int(position) < rows.count ? rows[Int(position)] : nil
        }
    }

    static func row(_ id: Int64, marked: Bool = false) -> FocusRowFfi {
        FocusRowFfi(
            kind: .conversation, id: id, thread: id, threads: [id], sender: "Ada Moreno", fromAddress: "ada@example.org",
            subject: "Atlas headcount numbers", preview: "Quick one.", time: "12:20",
            dayHeading: "Today · Saturday 26 September", unread: false, countBadge: nil, blockedBadge: nil,
            hasAttachments: false, sendState: nil, pills: [],
            marker: marked
                ? MarkerLineFfi(
            chip: "Question", spoken: "Question", automated: false, date: nil, quote: "Do you have the numbers?", status: nil,
                    note: nil, actions: [FocusRowActionFfi(command: "reply", label: "Reply")])
                : nil,
            writes: false, threadRow: nil, child: nil,
            validationCode: nil, copyCodeLabel: "Copy code", codeLabel: "Code")
    }

    static func table(_ rows: [FocusRowFfi?]) -> FocusListTable {
        let model = FocusListModel(source: Rows(rows)) { $0 == "reply" ? "e" : nil }
        let table = FocusListTable(model: model)
        table.scrollView.frame = NSRect(x: 0, y: 0, width: 1440, height: 800)
        table.listChanged(total: UInt32(rows.count))
        return table
    }

    @Test func theTableNeverSelectsARow() {
        let table = Self.table([Self.row(1), Self.row(2)])
        #expect(table.tableView(table.tableView, shouldSelectRow: 0) == false)
        #expect(table.tableView.selectionHighlightStyle == .none)
        #expect(table.tableView.usesAutomaticRowHeights == false)
    }

    @Test func aCoveredTableStaysMountedButCannotReceiveClicks() {
        let table = Self.table([Self.row(1, marked: true)])
        func page(_ covered: Bool) -> some View {
            FocusListView(table: table).pageOverlay {
                if covered { Text("Contacts") }
            }
        }
        let host = NSHostingView(rootView: page(false))
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 800, height: 600),
            styleMask: .titled, backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = host
        window.orderFront(nil)
        defer { window.close() }
        for covered in [false, true, false] {
            host.rootView = page(covered)
            host.layoutSubtreeIfNeeded()
            #expect(table.scrollView.isDescendant(of: host))
            let point = table.scrollView.convert(NSPoint(x: 48, y: 30), to: host.superview)
            let hit = host.hitTest(point)
            let hitsMail = hit?.isDescendant(of: table.scrollView) == true
            #expect(hitsMail == !covered)
        }
    }

    @Test func aBackgroundWindowKeepsTheCursorWithoutClaimingKeyboardFocus() {
        for row in [FocusRowView(), ResultRowBackground()] as [MailRowBackground] {
            row.isCursor = true
            row.isEmphasized = true
            #expect(row.cursorColor == .controlAccentColor)
            row.isEmphasized = false
            #expect(row.isCursor)
            #expect(row.cursorColor == .secondaryLabelColor)
            row.prepareForReuse()
            #expect(!row.isCursor)
        }
    }

    @Test func aRowsHeightIsItsShapesOnceItsPageHasArrived() {
        let table = Self.table([Self.row(1), Self.row(2, marked: true)])
        table.pageArrived(0)
        #expect(table.tableView(table.tableView, heightOfRow: 0) == 72)  // headed one-liner
        #expect(table.tableView(table.tableView, heightOfRow: 1) == 72)  // two lines
    }

    @Test func theGreyRowsOfAFirstSyncAreWhereTheFirstPageLands() {
        let table = Self.table([Self.row(1), Self.row(2)])
        table.pageArrived(0)
        let headed = table.tableView(table.tableView, heightOfRow: 0)
        let plain = table.tableView(table.tableView, heightOfRow: 1)
        #expect(CGFloat(SkeletonMetrics.row) == plain, "a grey row is a row's own height")
        #expect(
            CGFloat(SkeletonMetrics.dayHeadingBandAboveTheFirstRow + SkeletonMetrics.row) == headed,
            "the band above leaves the heading's room, so the first row lands on its grey one")
        #expect(
            SkeletonMetrics.count(height: Double(table.scrollView.frame.height)) > 5,
            "the greys fill the list rather than trailing off")
    }

    @Test(arguments: [800, 1024, 1440])
    func anInvitationReservesTheNoteBesideAccept(width: Int) throws {
        let note = "Clashes with Offsite prep"
        var row = Self.row(1)
        row.marker = MarkerLineFfi(
            chip: "Invite", spoken: "Invite", automated: false, date: "Wed 16 Dec · 10:00–10:45 AM",
            quote: nil, status: nil, note: note, actions: [
                FocusRowActionFfi(command: "accept_invite", label: "Accept"),
                FocusRowActionFfi(command: "decline_invite", label: "Decline"),
            ])
        let cell = FocusRowCell()
        cell.frame = NSRect(x: 0, y: 0, width: CGFloat(width), height: 72)
        cell.show(FocusRowModel(row) { $0 == "accept_invite" ? "y" : "Y" }, picked: false)
        cell.layoutSubtreeIfNeeded()
        let label = try #require(cell.subviews.compactMap { $0 as? NSTextField }.first { $0.stringValue == note })
        let accept = try #require(cell.subviews.compactMap { $0 as? FocusActionButton }.first { !$0.isHidden })
        #expect(label.frame.width >= label.intrinsicContentSize.width + 4)
        let start = FocusRowMetrics.columns(width: Double(width)).subjectX
        let date = Ink.width(try #require(row.marker?.date), Ink.date)
        #expect(label.frame.minX - 20 - FocusRowMetrics.gap >= start + date)
        #expect(label.frame.maxX < accept.frame.minX)
        #expect(accept.frame.minX - label.frame.maxX <= 16)
        #expect(cell.accessibilityLabel()?.contains(note) == true)
        cell.show(FocusRowModel(Self.row(2)) { _ in nil }, picked: false)
        #expect(label.isHidden || label.superview == nil)
    }

    @Test func aPressStaysWithItsMessageAcrossRepaintsAndReuse() throws {
        let cell = FocusRowCell()
        cell.frame = NSRect(x: 0, y: 0, width: 800, height: 72)
        let first = FocusRowModel(Self.row(1, marked: true)) { _ in nil }
        let next = FocusRowModel(Self.row(2, marked: true)) { _ in nil }
        cell.show(first, picked: false)
        cell.layoutSubtreeIfNeeded()
        let reply = try #require(cell.accessibilityChildren()?.first as? FocusActionButton)
        func mouse(_ type: NSEvent.EventType, x: CGFloat = 8) throws -> NSEvent {
            try #require(NSEvent.mouseEvent(
                with: type, location: reply.convert(NSPoint(x: x, y: 10), to: nil), modifierFlags: [],
                timestamp: 0, windowNumber: 0, context: nil, eventNumber: 1, clickCount: 1, pressure: 1))
        }
        var calls: [String] = []
        cell.onAction = { calls.append($0) }
        reply.mouseDown(with: try mouse(.leftMouseDown))
        cell.show(first, picked: true)
        reply.mouseUp(with: try mouse(.leftMouseUp))
        #expect(calls == ["reply"])
        reply.mouseDown(with: try mouse(.leftMouseDown))
        cell.show(next, picked: false)
        reply.mouseDragged(with: try mouse(.leftMouseDragged))
        reply.mouseUp(with: try mouse(.leftMouseUp))
        #expect(calls == ["reply"])
        reply.mouseDown(with: try mouse(.leftMouseDown))
        reply.mouseUp(with: try mouse(.leftMouseUp, x: -1))
        #expect(calls == ["reply"])
        #expect(reply.accessibilityPerformPress())
        #expect(calls == ["reply", "reply"])
    }

    @Test func cellsAreReused() {
        let table = Self.table([Self.row(1)])
        let first = table.cell(reusing: nil)
        let again = table.cell(reusing: first)
        #expect(first === again)
        #expect(table.cellsCreated == 1)
    }

    @Test func reuseKeepsTheActionSymbolAndUpdatesItsShortcutAndSelection() throws {
        let cell = FocusRowCell()
        cell.show(FocusRowModel(Self.row(1, marked: true)) { _ in "r" }, picked: false)
        let reply = try #require(cell.accessibilityChildren()?.first as? FocusActionButton)
        let icon = try #require(cell.subviews.compactMap { $0 as? NSImageView }.first { !$0.isHidden })
        let image = try #require(icon.image)
        #expect(!cell.isAccessibilitySelected())
        cell.show(FocusRowModel(Self.row(2, marked: true)) { _ in "e" }, picked: true)
        #expect(icon.image === image)
        #expect(cell.isAccessibilitySelected())
        #expect(reply.accessibilityLabel()?.contains("key e") == true)
        var changed = Self.row(2, marked: true)
        changed.marker?.actions = [FocusRowActionFfi(command: "snooze", label: "Snooze")]
        cell.show(FocusRowModel(changed) { _ in "b" }, picked: false)
        #expect(icon.image !== image)
        #expect(!cell.isAccessibilitySelected())
        #expect(reply.accessibilityLabel()?.contains("Snooze") == true)
    }

    @Test func theCursorOpensOnTheFirstRow() {
        let table = Self.table([Self.row(1), Self.row(2)])
        #expect(table.cursor == 0)
        table.tableView.layoutSubtreeIfNeeded()
        let ring = table.tableView.rowView(atRow: 0, makeIfNecessary: true) as? FocusRowView
        let plain = table.tableView.rowView(atRow: 1, makeIfNecessary: true) as? FocusRowView
        #expect(ring?.isCursor == true)
        #expect(plain?.isCursor == false)
    }

    @Test func aRowCodeShowsItsOwnCopyButtonAndCopiesExactlyTheCode() {
        var coded = Self.row(1)
        coded.validationCode = "483920"
        let table = Self.table([coded, Self.row(2)])
        table.pageArrived(0)
        table.tableView.layoutSubtreeIfNeeded()
        let cell = table.tableView(table.tableView, viewFor: nil, row: 0) as? FocusRowCell
        let copy = try! #require(cell?.codeButton)
        #expect(copy.isHidden == false)
        #expect(copy.accessibilityLabel() == "Copy code")
        var copied: String?
        table.onCopyCode = { copied = $0 }
        #expect(copy.accessibilityPerformPress())
        #expect(copied == "483920")
        let plain = table.tableView(table.tableView, viewFor: nil, row: 1) as? FocusRowCell
        #expect(plain?.codeButton.isHidden == true)
    }

    @Test func aReusedRowClearsTheCodeButton() {
        var coded = Self.row(1)
        coded.validationCode = "483920"
        let table = Self.table([coded])
        table.pageArrived(0)
        table.tableView.layoutSubtreeIfNeeded()
        let cell = table.tableView(table.tableView, viewFor: nil, row: 0) as? FocusRowCell
        #expect(cell?.codeButton.isHidden == false)
        let reused = table.cell(reusing: cell)
        reused.show(
            FocusRowModel(Self.row(2), binding: { _ in nil }), picked: false, cursor: false)
        #expect(reused.codeButton.isHidden == true)
    }

    @Test func anActionsKeycapIsTheBindings() {
        let table = Self.table([Self.row(1, marked: true)])
        let cell = table.tableView(table.tableView, viewFor: nil, row: 0) as? FocusRowCell
        #expect(cell?.shown?.marker?.actions.first?.cap == "e")
    }

    @Test func aPickerHangsUnderItsRowAtTheSubjectColumn() {
        let table = Self.table([Self.row(1), Self.row(2)])
        table.pageArrived(0)
        table.tableView.layoutSubtreeIfNeeded()
        let width = table.tableView.bounds.width
        let subject = CGFloat(FocusRowMetrics.columns(width: Double(width)).subjectX)
        let first = table.pickerAnchor(row: 0, width: 380)
        #expect(first == NSRect(x: subject, y: 32, width: 380, height: 40))
        let second = table.pickerAnchor(row: 1, width: 380)
        #expect(second == NSRect(x: subject, y: 72, width: 380, height: 40))
        #expect(table.pickerAnchor(row: 5, width: 380) == nil)
    }

    static func mixed(_ ids: [Int64]) -> [FocusRowFfi?] {
        ids.map { id in
            var made = row(id, marked: id % 3 == 0)
            made.dayHeading = "Day \(id / 4)"
            return made
        }
    }

    @Test func archivingTheCursorsRowNeverDrawsAFrameOfUnmeasuredRows() {
        // `FocusListChanged` arrives with the shrunken page already resident, so the table laid out
        // once at one-line heights before `FocusPageReady`: nothing between the two events may be
        // drawn.
        let before = Array(0..<60 as Range<Int64>)
        let source = Rows(Self.mixed(before))
        let model = FocusListModel(source: source) { _ in nil }
        let table = FocusListTable(model: model)
        table.scrollView.frame = NSRect(x: 0, y: 0, width: 1440, height: 800)
        table.listChanged(total: 60)
        table.pageArrived(0)
        table.pageArrived(1)
        table.tableView.layoutSubtreeIfNeeded()
        model.focus.apply(.focusCursor(position: 30, toTop: false))
        table.apply(.cursor(previous: 0, toTop: false))
        table.tableView.layoutSubtreeIfNeeded()
        let ringBefore = table.tableView.rect(ofRow: 30).minY - table.scrollView.contentView.bounds.minY

        source.rows = Self.mixed(before.filter { $0 != 30 })
        table.listChanged(total: 59)
        table.tableView.layoutSubtreeIfNeeded()

        let truth = FocusListModel(source: source) { _ in nil }
        truth.reset(total: 59)
        _ = truth.pageArrived(0)
        _ = truth.pageArrived(1)
        let visible = table.tableView.rows(in: table.tableView.visibleRect)
        #expect(visible.length > 0)
        for row in visible.location..<(visible.location + visible.length) {
            #expect(table.tableView.rect(ofRow: row).height == CGFloat(truth.height(at: row)), "row \(row)")
        }
        let ringAfter = table.tableView.rect(ofRow: 30).minY - table.scrollView.contentView.bounds.minY
        #expect(abs(ringAfter - ringBefore) < 1)
    }
}

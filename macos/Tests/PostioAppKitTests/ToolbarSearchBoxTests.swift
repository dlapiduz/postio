import AppKit
import PostioFFI
import SwiftUI
import Testing

@testable import PostioAppKit
@testable import PostioKit

@MainActor
@Suite struct ToolbarSearchBoxTests {
    @MainActor final class Delegate: NSObject, NSToolbarDelegate {
        let box = ToolbarSearchBox()
        static let compose = NSToolbarItem.Identifier("test.compose")
        static let search = NSToolbarItem.Identifier("test.search")

        func toolbarDefaultItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
            [Self.compose, .flexibleSpace, Self.search]
        }

        func toolbarAllowedItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
            toolbarDefaultItemIdentifiers(toolbar)
        }

        func toolbar(
            _ toolbar: NSToolbar, itemForItemIdentifier identifier: NSToolbarItem.Identifier,
            willBeInsertedIntoToolbar flag: Bool
        ) -> NSToolbarItem? {
            switch identifier {
            case Self.compose:
                let item = NSToolbarItem(itemIdentifier: identifier)
                item.image = NSImage(systemSymbolName: "square.and.pencil", accessibilityDescription: "Compose")
                item.label = "Compose"
                return item
            case Self.search:
                return box.item(identifier)
            default:
                return nil
            }
        }
    }

    @MainActor final class GroupedDelegate: NSObject, NSToolbarDelegate {
        let box = ToolbarSearchBox()
        let syncText = ToolbarSyncText()
        var sectionsView: NSView?
        static let compose = NSToolbarItem.Identifier("test.compose")
        static let sections = NSToolbarItem.Identifier("test.sections")
        static let sync = NSToolbarItem.Identifier("test.sync")
        static let search = NSToolbarItem.Identifier("test.search")

        func toolbarDefaultItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
            [Self.compose, .flexibleSpace, Self.sections, .flexibleSpace, Self.sync, .space, Self.search]
        }

        func toolbarAllowedItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
            toolbarDefaultItemIdentifiers(toolbar)
        }

        func toolbar(
            _ toolbar: NSToolbar, itemForItemIdentifier identifier: NSToolbarItem.Identifier,
            willBeInsertedIntoToolbar flag: Bool
        ) -> NSToolbarItem? {
            switch identifier {
            case Self.compose:
                let item = NSToolbarItem(itemIdentifier: identifier)
                item.image = NSImage(systemSymbolName: "square.and.pencil", accessibilityDescription: "Compose")
                item.label = "Compose"
                return item
            case Self.sections:
                let item = NSToolbarItem(itemIdentifier: identifier)
                let tabs = [
                    SectionTabFfi(label: "Mail", command: "mail", key: "⌘1", selected: true),
                    SectionTabFfi(label: "Calendar", command: "calendar", key: "⌘2", selected: false),
                    SectionTabFfi(label: "Today", command: "today", key: "⌘3", selected: false),
                ]
                let view = NSHostingView(rootView: SectionControl(tabs: tabs) { _ in })
                sectionsView = view
                item.view = view
                item.label = "Sections"
                return item
            case Self.sync:
                let item = NSToolbarItem(itemIdentifier: identifier)
                syncText.show(SyncLabel(text: "Synced 6:34 PM", mark: .synced))
                item.view = syncText.field
                item.label = "Sync"
                return item
            case Self.search:
                return box.item(identifier)
            default:
                return nil
            }
        }
    }

    @MainActor final class EndsOfEditing: NSObject {
        let box: ToolbarSearchBox
        var readAsLeaving = 0

        init(_ box: ToolbarSearchBox) { self.box = box }

        @objc func ended(_ note: Notification) {
            if !box.restyling { readAsLeaving += 1 }
        }
    }

    static func screenHolds(_ width: CGFloat) -> Bool {
        (NSScreen.main?.visibleFrame.width ?? 0) >= width
    }

    static func window(width: CGFloat) -> (NSWindow, Delegate) {
        Self.makeWindow(width: width) { Delegate() }
    }

    static func groupedWindow(width: CGFloat) -> (NSWindow, GroupedDelegate) {
        Self.makeWindow(width: width) { GroupedDelegate() }
    }

    static func makeWindow<D: NSToolbarDelegate>(width: CGFloat, _ makeDelegate: () -> D) -> (NSWindow, D) {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 40, width: width, height: 700),
            styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
            backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.titleVisibility = .hidden
        window.toolbarStyle = .unified
        let delegate = makeDelegate()
        let toolbar = NSToolbar(identifier: "ToolbarSearchBoxTests.\(Int(width)).\(UUID().uuidString)")
        toolbar.delegate = delegate
        toolbar.displayMode = .iconOnly
        toolbar.allowsUserCustomization = false
        window.toolbar = toolbar
        window.orderFront(nil)
        #expect(window.frame.width == width, "as wide as asked: the screen holds it")
        return (window, delegate)
    }

    static func frame(of box: NSView, in window: NSWindow) -> CGRect {
        window.contentView?.superview?.layoutSubtreeIfNeeded()
        return window.convertToScreen(box.convert(box.bounds, to: nil))
    }

    @Test func narrowSearchLeavesRoomForThreeSectionsAndSync() {
        let (window, delegate) = Self.groupedWindow(width: 800)
        defer { window.close() }
        let box = delegate.box
        box.restingCap = "⌘K"
        box.restingPlaceholder = "Search mail or run a command"
        box.open(false, windowWidth: 800)
        _ = Self.frame(of: box, in: window)
        let label = box.field.placeholderAttributedString?.size().width ?? 0
        #expect(label > 0)
        #expect(label <= box.field.bounds.width, "\(label) required in \(box.field.bounds.width)")
        #expect(window.toolbar?.visibleItems?.contains { $0.itemIdentifier == GroupedDelegate.sync } == true)
        #expect(box.fittingSize.width <= 258 + 2 * ToolbarSearchBox.inset)
        delegate.syncText.fit(windowWidth: 800)
        let synced = "Synced 10:21 PM"
        delegate.syncText.show(SyncLabel(text: synced, mark: .synced))
        _ = Self.frame(of: box, in: window)
        #expect(delegate.syncText.field.stringValue.contains(synced))
        #expect(window.toolbar?.visibleItems?.contains { $0.itemIdentifier == GroupedDelegate.sync } == true)
        let progress = "Syncing 12,408 of 18,204"
        delegate.syncText.show(SyncLabel(text: progress, mark: .syncing))
        _ = Self.frame(of: box, in: window)
        #expect(window.toolbar?.visibleItems?.contains { $0.itemIdentifier == GroupedDelegate.sync } == true)
        #expect(delegate.syncText.field.accessibilityLabel() == progress)
        #expect(delegate.syncText.field.toolTip == progress)
        delegate.syncText.fit(windowWidth: 1024)
        #expect(delegate.syncText.field.stringValue.contains(progress))
        box.open(true, windowWidth: 800)
        #expect(box.fittingSize.width >= CommandBarGeometry.fieldWidth(window: 800))
        box.open(false, windowWidth: 1024)
        #expect(box.fittingSize.width >= CommandBarGeometry.restingWidth)
    }

    @Test func atRestTheFieldSaysLessThanOpened() {
        let box = ToolbarSearchBox()
        box.restingPlaceholder = "Search mail or run a command"
        box.placeholder = "Search mail, people and files, or type > for commands"
        #expect(box.field.placeholderAttributedString?.string == "Search mail or run a command")
        box.open(true, windowWidth: 1440)
        #expect(
            box.field.placeholderAttributedString?.string
                == "Search mail, people and files, or type > for commands")
        box.open(false, windowWidth: 1440)
        #expect(box.field.placeholderAttributedString?.string == "Search mail or run a command")
    }

    @Test func openedTheFieldGrowsLeftwardWithItsRightEdge12FromTheWindows() {
        Self.opens(width: 1024)
    }

    @Test(.enabled("the screen is narrower than the design's window") {
        await ToolbarSearchBoxTests.screenHolds(1440)
    })
    func openedAt1440TheFieldIs860() {
        Self.opens(width: 1440)
    }

    static func opens(width: CGFloat) {
        let (window, delegate) = Self.window(width: width)
        defer { window.close() }
        let box = delegate.box
        let resting = Self.frame(of: box.frameView, in: window)

        box.open(true, windowWidth: width)
        let field = Self.frame(of: box.frameView, in: window)

        #expect(field.width == CommandBarGeometry.fieldWidth(window: width))
        #expect(width != 1440 || field.width == 860)
        Self.expectRightEdge(of: box, at: field, in: window)
        #expect(field.maxX == resting.maxX, "it grows leftward")
        #expect(field.height == ToolbarSearchBox.openHeight)
        #expect(field.midY == resting.midY, "on the toolbar's middle")
        #expect(box.ringed)

        let panel = CommandBarGeometry.frame(field: field, window: window.frame, height: 390)
        #expect(panel.minX == field.minX, "the panel hangs from the field's left edge")
        #expect(panel.width == field.width, "with its width")
        #expect(panel.maxY == field.minY - CommandBarGeometry.gap, "6 below it")
    }

    @Test func atRestItIs320By28AndClosingPutsItBack() {
        let (window, delegate) = Self.window(width: 1024)
        defer { window.close() }
        let box = delegate.box
        let resting = Self.frame(of: box.frameView, in: window)
        #expect(resting.width == CommandBarGeometry.restingWidth)
        #expect(resting.height == ToolbarSearchBox.restingHeight)
        #expect(!box.ringed)

        box.open(true, windowWidth: 1024)
        box.open(false, windowWidth: 1024)
        let back = Self.frame(of: box.frameView, in: window)
        #expect(back == resting)
        #expect(!box.ringed)
    }

    @Test func thePanelHangsFromTheBoxNotTheTextInsideIt() {
        let box = ToolbarSearchBox()
        #expect(box.field.frameView === box.frameView)
    }

    static func growCycle(toolbar: NSToolbar, box: ToolbarSearchBox, windowWidth: CGFloat) {
        func rebuildLeading(withSync: Bool) {
            let leading = toolbar.items.dropLast().map(\.itemIdentifier)
                .filter { withSync || ($0 != GroupedDelegate.sync && $0 != .space) }
            while toolbar.items.count > 1 { toolbar.removeItem(at: 0) }
            for (index, id) in leading.enumerated() { toolbar.insertItem(withItemIdentifier: id, at: index) }
        }
        rebuildLeading(withSync: false)
        box.open(true, windowWidth: windowWidth)
        rebuildLeading(withSync: true)
        box.open(false, windowWidth: windowWidth)
    }

    @Test func theFieldReturnsToItsRestingEdgeAfterTheBarOpensAndCloses() {
        let (window, delegate) = Self.groupedWindow(width: 1024)
        defer { window.close() }
        let box = delegate.box
        let resting = Self.frame(of: box.frameView, in: window)

        Self.growCycle(toolbar: window.toolbar!, box: box, windowWidth: 1024)

        let after = Self.frame(of: box.frameView, in: window)
        #expect(after.width == resting.width && after.height == resting.height, "its size is unchanged")
        #expect(after.minY == resting.minY, "it is back on the toolbar's row")
        #expect(after.maxX == resting.maxX, "back on its resting edge, not clipped past the window's")
        Self.expectRightEdge(of: box, at: after, in: window)
    }

    static func expectRightEdge(of box: ToolbarSearchBox, at field: CGRect, in window: NSWindow) {
        if ToolbarGlass.isDrawn {
            #expect(box.frameView.frame == box.bounds, "the field is its capsule, with no gap inside it")
            #expect(field.maxX <= window.frame.maxX - 8, "inside the window")
        } else {
            #expect(window.frame.maxX - field.maxX == CommandBarGeometry.edge, "its right edge 12 from the window's")
        }
    }

    @Test(.enabled("the screen is narrower than the design's window") {
        await ToolbarSearchBoxTests.screenHolds(1440)
    })
    func aClickInTheFieldAfterTheBarOpensAndClosesFocusesIt() {
        let (window, delegate) = Self.groupedWindow(width: 1440)
        defer { window.close() }
        let box = delegate.box

        Self.growCycle(toolbar: window.toolbar!, box: box, windowWidth: 1440)

        let frame = Self.frame(of: box.frameView, in: window)
        let centerInWindow = window.convertPoint(fromScreen: CGPoint(x: frame.midX, y: frame.midY))
        let hit = window.contentView?.superview?.hitTest(centerInWindow)
        var ancestor: NSView? = hit
        var reachesField = false
        while let view = ancestor {
            if view === box.field || view === box.frameView {
                reachesField = true
                break
            }
            ancestor = view.superview
        }
        #expect(
            reachesField,
            "a click at the field's centre reaches the field, not whatever the glass platter put there")

        _ = window.makeFirstResponder(nil)
        hit?.mouseDown(with: NSEvent.mouseEvent(
            with: .leftMouseDown, location: centerInWindow, modifierFlags: [], timestamp: 0,
            windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)!)
        #expect(
            TypingResponder.isTyping(window.firstResponder),
            "the keystroke that follows lands as typing, not a command `KeyMonitor` resolves (e.g. compose on c)")

        let down = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: window.windowNumber,
            context: nil, characters: "t", charactersIgnoringModifiers: "t", isARepeat: false, keyCode: 17)!
        window.sendEvent(down)
        #expect(box.field.stringValue.contains("t"), "the character typed after the click reached the field")
    }

    @Test func theFieldsEditingSessionSurvivesTheBarOpeningAndClosing() {
        let (window, delegate) = Self.groupedWindow(width: 1024)
        defer { window.close() }
        let box = delegate.box
        let toolbar = window.toolbar!

        func rebuildLeading(withSync: Bool) {
            let leading = toolbar.items.dropLast().map(\.itemIdentifier)
                .filter { withSync || ($0 != GroupedDelegate.sync && $0 != .space) }
            while toolbar.items.count > 1 { toolbar.removeItem(at: 0) }
            for (index, id) in leading.enumerated() { toolbar.insertItem(withItemIdentifier: id, at: index) }
        }

        _ = window.makeFirstResponder(box.field)
        let editor = window.firstResponder
        #expect(TypingResponder.isTyping(editor))

        rebuildLeading(withSync: false)
        box.open(true, windowWidth: 1024)
        #expect(window.firstResponder === editor, "still editing right after the bar opens")

        rebuildLeading(withSync: true)
        box.open(false, windowWidth: 1024)
        #expect(window.firstResponder === editor, "still editing right after the bar closes")
    }

    @Test func aClickedFieldOpeningTheBarIsNotReadAsLeavingSearch() {
        let (window, delegate) = Self.groupedWindow(width: 1024)
        defer { window.close() }
        let box = delegate.box
        box.restingPlaceholder = "Search mail or run a command"
        box.placeholder = "Search mail, people and files, or type > for commands"
        _ = window.makeFirstResponder(box.field)

        let ends = EndsOfEditing(box)
        NotificationCenter.default.addObserver(
            ends, selector: #selector(EndsOfEditing.ended), name: NSControl.textDidEndEditingNotification,
            object: box.field)
        defer { NotificationCenter.default.removeObserver(ends) }
        box.open(true, windowWidth: 1024)

        #expect(
            ends.readAsLeaving == 0,
            "the placeholder swap ends the edit; read as leaving, the bar closed and `c` composed")
        #expect(TypingResponder.isTyping(window.firstResponder), "still editing once the bar is open")
    }

    @Test(.enabled(if: ToolbarGlass.isDrawn))
    func atRestOnGlassTheToolbarsCapsuleIsTheFieldsOnlyBackground() {
        let box = ToolbarSearchBox()
        box.frameView.updateLayer()
        let layer = box.frameView.layer
        #expect(layer?.backgroundColor?.alpha ?? 0 == 0, "no fill of its own inside the capsule")
        #expect(layer?.borderWidth == 0, "no outline of its own inside the capsule")

        box.open(true, windowWidth: 1024)
        box.frameView.updateLayer()
        #expect(layer?.borderWidth == SearchFieldChrome.ringWidth, "opened, it still rings")
    }

    @Test func aSpaceSitsBetweenSyncAndSearchSoTheyDoNotShareAGlassBackground() {
        let items = MainToolbarLayout.inboxItems
        guard let syncAt = items.firstIndex(of: MainToolbarLayout.sync),
              let searchAt = items.firstIndex(of: MainToolbarLayout.search)
        else {
            Issue.record("sync or search missing from the inbox toolbar's items")
            return
        }
        #expect(searchAt == syncAt + 2, "exactly one item, the space, sits between them")
        #expect(items[syncAt + 1] == .space, "macOS 26+ only groups items with nothing between them")
    }

    @Test func theResultsBarsBackQueryAndSaveEachHaveTheirOwnCapsule() {
        let items = MainToolbarLayout.resultsItems
        let controls = [MainToolbarLayout.back, MainToolbarLayout.query, MainToolbarLayout.save]
        let at = controls.compactMap { items.firstIndex(of: $0) }
        #expect(at.count == controls.count, "back, query and save are all in the results bar")
        for (left, right) in zip(at, at.dropFirst()) {
            #expect(right == left + 2 && items[left + 1] == .space, "a space between neighbours keeps them apart")
        }
    }

    @Test(.enabled(if: ToolbarGlass.isDrawn))
    func atRestOnGlassTheResultsQueryHasNoBoxInsideItsCapsule() {
        let box = ResultsQueryBox()
        box.updateLayer()
        #expect(box.layer?.backgroundColor?.alpha ?? 0 == 0, "no fill of its own inside the capsule")
        #expect(box.layer?.borderWidth == 0, "no outline of its own inside the capsule")

        box.editing = true
        box.updateLayer()
        #expect(box.layer?.borderWidth == SearchFieldChrome.ringWidth, "editing, it still rings")
    }
}

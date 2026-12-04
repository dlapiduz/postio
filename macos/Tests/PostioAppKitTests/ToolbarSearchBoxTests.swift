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
        static let compose = NSToolbarItem.Identifier("test.compose")
        static let sections = NSToolbarItem.Identifier("test.sections")
        static let sync = NSToolbarItem.Identifier("test.sync")
        static let search = NSToolbarItem.Identifier("test.search")

        func toolbarDefaultItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
            [Self.compose, .flexibleSpace, Self.sections, .flexibleSpace, Self.sync, Self.search]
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
                ]
                item.view = NSHostingView(rootView: SectionControl(tabs: tabs) { _ in })
                item.label = "Sections"
                return item
            case Self.sync:
                let item = NSToolbarItem(itemIdentifier: identifier)
                item.view = NSHostingView(
                    rootView: ToolbarSyncLabel(label: SyncLabel(text: "Synced 6:34 PM", mark: .synced)))
                item.label = "Sync"
                return item
            case Self.search:
                return box.item(identifier)
            default:
                return nil
            }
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
        #expect(window.frame.maxX - field.maxX == CommandBarGeometry.edge, "its right edge 12 from the window's")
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
        func rebuild(withSync: Bool) {
            let ids = toolbar.items.map(\.itemIdentifier).filter { withSync || $0 != GroupedDelegate.sync }
            while !toolbar.items.isEmpty { toolbar.removeItem(at: 0) }
            for (index, id) in ids.enumerated() { toolbar.insertItem(withItemIdentifier: id, at: index) }
        }
        rebuild(withSync: false)
        box.open(true, windowWidth: windowWidth)
        rebuild(withSync: true)
        box.open(false, windowWidth: windowWidth)
    }

    @Test func theFieldReturnsToItsRestingEdgeAfterTheBarOpensAndCloses() {
        let (window, delegate) = Self.groupedWindow(width: 1024)
        defer { window.close() }
        let box = delegate.box
        let resting = Self.frame(of: box.frameView, in: window)

        Self.growCycle(toolbar: window.toolbar!, box: box, windowWidth: 1024)

        let after = Self.frame(of: box.frameView, in: window)
        #expect(after == resting, "closing the bar puts the field back exactly where it was")
        #expect(
            window.frame.maxX - after.maxX == CommandBarGeometry.edge,
            "its right edge is still 12 from the window's, not clipped past it")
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
    }
}

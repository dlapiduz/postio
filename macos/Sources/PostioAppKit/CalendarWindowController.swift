import AppKit
import PostioFFI
import PostioKit
import SwiftUI

@MainActor
public final class CalendarWindowController: NSObject, NSWindowDelegate {
    public static let autosaveName = "PostioCalendarWindow"

    private let window: NSWindow
    private let session: PostioSession
    private var closingForTheController = false

    public init(model: CalendarModel, session: PostioSession) {
        self.session = session
        window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1100, height: 760),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered, defer: false)
        super.init()
        window.title = "Calendar"
        window.isReleasedWhenClosed = false
        let hosting = NSHostingView(rootView: CalendarScreen(model: model))
        hosting.sizingOptions = []
        window.contentView = hosting
        window.minSize = NSSize(width: 720, height: 480)
        KeyWindowTracker.tag(window, as: .calendar)
        if !window.setFrameUsingName(Self.autosaveName) { window.center() }
        window.setFrameAutosaveName(Self.autosaveName)
        window.delegate = self
    }

    public func present() {
        window.makeKeyAndOrderFront(nil)
    }

    public func close() {
        closingForTheController = true
        window.close()
    }

    public func windowWillClose(_ notification: Notification) {
        guard !closingForTheController else { return }
        session.invoke("pop_in")
    }

    public func windowDidBecomeKey(_ notification: Notification) {
        session.focusWindowFocused(.calendar)
    }

    public func windowDidResignKey(_ notification: Notification) {
        session.focusWindowFocused(.main)
    }
}

import AppKit
import Testing

@testable import PostioAppKit
@testable import PostioKit

@MainActor
@Suite(.enabled(if: ToolbarGlass.isDrawn))
struct ToolbarGlassTests {
    @available(macOS 26.0, *)
    static func onGlass(_ view: NSView) -> Bool {
        sequence(first: view, next: \.superview).contains { $0 is NSGlassEffectView }
    }

    static func glassIsMeasurable() -> Bool {
        guard #available(macOS 26.0, *) else { return false }
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 40, width: 1024, height: 300),
            styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
            backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.toolbarStyle = .unified
        let delegate = ToolbarSearchBoxTests.GroupedDelegate()
        let toolbar = NSToolbar(identifier: "ToolbarGlassTests.probe.\(UUID().uuidString)")
        toolbar.delegate = delegate
        window.toolbar = toolbar
        window.orderFront(nil)
        defer { window.close() }
        window.contentView?.superview?.layoutSubtreeIfNeeded()
        return delegate.sectionsView.map(onGlass) ?? false
    }

    @available(macOS 26.0, *)
    static func capsule(around view: NSView) -> CGRect? {
        sequence(first: view, next: \.superview).first { $0 is NSGlassEffectView }
            .map { $0.convert($0.bounds, to: nil) }
    }

    @Test(.enabled("this Mac draws no glass views to measure") { await ToolbarGlassTests.glassIsMeasurable() })
    func theSelectedSectionSitsAsFarFromEverySideOfItsCapsule() {
        guard #available(macOS 26.0, *) else { return }
        let (window, delegate) = ToolbarSearchBoxTests.groupedWindow(width: 1024)
        defer { window.close() }
        window.contentView?.superview?.layoutSubtreeIfNeeded()
        guard let sections = delegate.sectionsView, let capsule = Self.capsule(around: sections) else {
            Issue.record("the sections sit in no capsule")
            return
        }
        let above = (capsule.height - SectionControl.segmentHeight) / 2
        #expect(abs(above - SectionControl.trackInset) < 0.5, "as far from the top and bottom as from the ends")
    }

    @Test(.enabled("this Mac draws no glass views to measure") { await ToolbarGlassTests.glassIsMeasurable() })
    func theOpenRingTracesTheSearchCapsule() {
        guard #available(macOS 26.0, *) else { return }
        let (window, delegate) = ToolbarSearchBoxTests.groupedWindow(width: 1024)
        defer { window.close() }
        let box = delegate.box
        box.open(true, windowWidth: 1024)
        window.contentView?.superview?.layoutSubtreeIfNeeded()
        box.frameView.updateLayer()
        guard let capsule = Self.capsule(around: box.frameView) else {
            Issue.record("search sits in no capsule")
            return
        }
        let ring = box.frameView.convert(box.frameView.bounds, to: nil)
        #expect(abs(ring.width - capsule.width) < 0.5 && abs(ring.height - capsule.height) < 0.5, "no gap inside it")
        #expect(box.frameView.layer?.cornerRadius == ring.height / 2, "the ring is a capsule too")
    }

    static func gray(_ color: NSColor, over below: CGFloat, in appearance: NSAppearance.Name) -> CGFloat {
        var composed: CGFloat = 0
        NSAppearance(named: appearance)?.performAsCurrentDrawingAppearance {
            guard let rgb = color.usingColorSpace(.sRGB) else { return }
            composed = below * (1 - rgb.alphaComponent) + rgb.redComponent * rgb.alphaComponent
        }
        return composed
    }

    @Test(.enabled("this Mac draws no glass views to measure") { await ToolbarGlassTests.glassIsMeasurable() })
    func theSyncStatusSitsOnTheBarNotInACapsule() {
        guard #available(macOS 26.0, *) else { return }
        let (window, delegate) = ToolbarSearchBoxTests.groupedWindow(width: 1024)
        defer { window.close() }
        window.contentView?.superview?.layoutSubtreeIfNeeded()
        guard let sections = delegate.sectionsView else {
            Issue.record("the sections were never put in the toolbar")
            return
        }
        #expect(Self.onGlass(sections), "the probe sees the capsule a custom view gets")
        #expect(delegate.syncText.field.window === window, "the status is in the toolbar")
        #expect(!Self.onGlass(delegate.syncText.field), "a status in a capsule reads as a button")
        #expect(delegate.syncText.field.stringValue.contains("Synced 6:34 PM"))
    }

    @Test func theSyncStatusSaysAFailureInRed() {
        let text = ToolbarSyncText()
        text.show(SyncLabel(text: "Sync failed", mark: .failed))
        let said = text.field.attributedStringValue
        let color = said.attribute(.foregroundColor, at: said.length - 1, effectiveRange: nil) as? NSColor
        #expect(color == .systemRed)
        text.show(nil)
        #expect(text.field.stringValue.isEmpty, "no label, no words")
    }

    @Test func aCalendarAccountThatNeedsThePersonTakesTheLineInOrangeUntilItIsFixed() {
        let text = ToolbarSyncText()
        let synced = SyncLabel(text: "Synced 6:34 PM", mark: .synced)
        text.show(synced, trouble: "iCloud needs a new password")
        let said = text.field.attributedStringValue
        #expect(text.field.stringValue.contains("iCloud needs a new password"))
        #expect(!text.field.stringValue.contains("Synced"))
        #expect(said.attribute(.foregroundColor, at: said.length - 1, effectiveRange: nil) as? NSColor == .systemOrange)
        text.show(synced, trouble: nil)
        #expect(text.field.stringValue.contains("Synced 6:34 PM"))
    }

    @Test func theSectionsDrawNoTrackInsideTheirCapsule() {
        #expect(!SectionControl.drawsTrack, "a track of their own reads as a box in a pill")
    }

    @Test func theSelectedSectionIsACapsuleLikeTheOneItSitsIn() {
        #expect(SectionControl.segmentRadius * 2 >= SectionControl.segmentHeight)
    }

    @Test(arguments: [
        (NSAppearance.Name.darkAqua, CGFloat(66) / 255),
        (NSAppearance.Name.aqua, CGFloat(1)),
    ])
    func theSelectedSectionStandsOutFromItsCapsuleAsMacOSDrawsIt(appearance: NSAppearance.Name, capsule: CGFloat) {
        let selected = Self.gray(SectionControl.selectedFill, over: capsule, in: appearance)
        let step = appearance == .darkAqua ? selected - capsule : capsule - selected
        #expect(step > 0.04, "lighter than the capsule in dark, darker in light: not a hole")
    }
}

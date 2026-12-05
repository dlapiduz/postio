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

    static func gray(_ color: NSColor, over below: CGFloat, in appearance: NSAppearance.Name) -> CGFloat {
        var composed: CGFloat = 0
        NSAppearance(named: appearance)?.performAsCurrentDrawingAppearance {
            guard let rgb = color.usingColorSpace(.sRGB) else { return }
            composed = below * (1 - rgb.alphaComponent) + rgb.redComponent * rgb.alphaComponent
        }
        return composed
    }

    @Test func theSyncStatusSitsOnTheBarNotInACapsule() {
        guard #available(macOS 26.0, *) else { return }
        let (window, delegate) = ToolbarSearchBoxTests.groupedWindow(width: 1300)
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

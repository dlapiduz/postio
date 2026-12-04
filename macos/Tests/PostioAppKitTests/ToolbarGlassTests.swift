import Testing

@testable import PostioAppKit
@testable import PostioKit

@MainActor
@Suite(.enabled(if: ToolbarGlass.isDrawn))
struct ToolbarGlassTests {
    @Test func theSyncLabelsCapsuleHasEvenEnds() {
        #expect(
            ToolbarSyncLabel.trailing == ToolbarSyncLabel.leading,
            "the time ran into the capsule's right end")
    }

    @Test func theSectionsDrawNoTrackInsideTheirCapsule() {
        #expect(!SectionControl.drawsTrack, "a track of their own reads as a box in a pill")
    }

    @Test func theSelectedSectionIsACapsuleLikeTheOneItSitsIn() {
        #expect(SectionControl.segmentRadius * 2 >= SectionControl.segmentHeight)
    }
}
